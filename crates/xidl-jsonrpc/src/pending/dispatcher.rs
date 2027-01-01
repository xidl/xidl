use super::{Pending, PendingRequest};
use crate::{Error, JSONRPC_VERSION, RpcNotification, RpcRequest};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

/// Encodes and writes outbound JSON-RPC messages for a [`RequestDispatcher`].
pub(crate) trait RpcWriter {
    type Frame: Send;

    fn encode<T: Serialize>(&self, message: &T) -> Result<Self::Frame, Error>;

    fn write_frame(&self, frame: Self::Frame) -> impl Future<Output = Result<(), Error>> + Send;

    fn close_writer(&self) -> impl Future<Output = Result<(), Error>> + Send {
        async { Ok(()) }
    }
}

/// Reads inbound JSON-RPC values for a [`RequestDispatcher`] background loop.
pub(crate) trait RpcReader: Send + 'static {
    fn next_value(&mut self) -> impl Future<Output = Result<Option<Value>, Error>> + Send;
}

/// Configuration for a [`RequestDispatcher`].
pub(crate) struct DispatcherConfig {
    pub(crate) first_request_id: u64,
    pub(crate) request_timeout: Duration,
    pub(crate) write_error_message: &'static str,
}

/// Shared request multiplexing and lifecycle state for concurrent RPC clients.
pub(crate) struct RequestDispatcher<W> {
    writer: W,
    pending: Arc<Pending>,
    next_id: AtomicU64,
    request_timeout: Duration,
    write_error_message: &'static str,
    closed: Arc<AtomicBool>,
    read_task: JoinHandle<()>,
}

impl<W> RequestDispatcher<W>
where
    W: RpcWriter,
{
    /// Creates a dispatcher and spawns its background response-routing loop.
    pub(crate) fn new<R>(
        writer: W,
        reader: R,
        config: DispatcherConfig,
        notifications: Option<mpsc::Sender<Value>>,
    ) -> Self
    where
        R: RpcReader,
    {
        let pending = Arc::new(Pending::new());
        let closed = Arc::new(AtomicBool::new(false));
        let read_task =
            Self::spawn_dispatch(reader, pending.clone(), closed.clone(), notifications);
        Self {
            writer,
            pending,
            next_id: AtomicU64::new(config.first_request_id),
            request_timeout: config.request_timeout,
            write_error_message: config.write_error_message,
            closed,
            read_task,
        }
    }

    /// Sends a JSON-RPC request and awaits its correlated response.
    pub(crate) async fn call<P, T>(&self, method: &str, params: P) -> Result<T, Error>
    where
        P: Serialize,
        T: DeserializeOwned,
    {
        self.call_with_timeout(method, params, self.request_timeout)
            .await
    }

    /// Sends a JSON-RPC request and awaits its correlated response under a single `timeout`.
    pub(crate) async fn call_with_timeout<P, T>(
        &self,
        method: &str,
        params: P,
        timeout: Duration,
    ) -> Result<T, Error>
    where
        P: Serialize,
        T: DeserializeOwned,
    {
        if self.is_closed() {
            return Err(Error::Protocol("rpc client closed"));
        }
        let request_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let frame = self.writer.encode(&RpcRequest {
            jsonrpc: JSONRPC_VERSION,
            id: request_id,
            method,
            params,
        })?;
        let (sender, receiver) = oneshot::channel();
        self.pending.insert(request_id, sender);
        let _guard = PendingRequest::new(request_id, self.pending.clone());
        // Re-check after inserting so a concurrent reader exit cannot leave
        // this entry stranded until request_timeout.
        if self.closed.load(Ordering::SeqCst) {
            return Err(Error::Protocol("rpc client closed"));
        }
        let deadline = tokio::time::Instant::now().checked_add(timeout);
        if let Err(error) = self.write_with_deadline(frame, deadline).await {
            self.fail_on_write_error();
            return Err(error);
        }
        let outcome = match deadline {
            Some(deadline) => match tokio::time::timeout_at(deadline, receiver).await {
                Ok(received) => received,
                Err(_) => return Err(Error::RequestTimeout),
            },
            None => receiver.await,
        };
        match outcome {
            Ok(Ok(value)) => serde_json::from_value(value).map_err(Error::from),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(Error::Protocol("rpc request canceled")),
        }
    }

    /// Sends a fire-and-forget JSON-RPC notification.
    pub(crate) async fn notify<P>(&self, method: &str, params: P) -> Result<(), Error>
    where
        P: Serialize,
    {
        if self.is_closed() {
            return Err(Error::Protocol("rpc client closed"));
        }
        let frame = self.writer.encode(&RpcNotification {
            jsonrpc: JSONRPC_VERSION,
            method,
            params,
        })?;
        let deadline = tokio::time::Instant::now().checked_add(self.request_timeout);
        if let Err(error) = self.write_with_deadline(frame, deadline).await {
            self.fail_on_write_error();
            return Err(error);
        }
        Ok(())
    }

    async fn write_with_deadline(
        &self,
        frame: W::Frame,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<(), Error> {
        match deadline {
            Some(deadline) => {
                match tokio::time::timeout_at(deadline, self.writer.write_frame(frame)).await {
                    Ok(result) => result,
                    Err(_) => Err(Error::RequestTimeout),
                }
            }
            None => self.writer.write_frame(frame).await,
        }
    }

    /// Returns whether the underlying stream has been marked closed.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Marks the dispatcher closed, fails pending calls, and flushes the writer.
    pub(crate) async fn close(&self) -> Result<(), Error> {
        self.closed.store(true, Ordering::SeqCst);
        self.pending.fail_all("rpc client closed");
        self.read_task.abort();
        self.writer.close_writer().await
    }

    fn fail_on_write_error(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.pending.fail_all(self.write_error_message);
        self.read_task.abort();
    }

    fn spawn_dispatch<R>(
        mut reader: R,
        pending: Arc<Pending>,
        closed: Arc<AtomicBool>,
        notifications: Option<mpsc::Sender<Value>>,
    ) -> JoinHandle<()>
    where
        R: RpcReader,
    {
        tokio::spawn(async move {
            let close_error = loop {
                match reader.next_value().await {
                    Ok(Some(value)) => {
                        pending.route(value, &mut |item| {
                            if let Some(tx) = notifications.as_ref() {
                                let _ = tx.try_send(item);
                            }
                        });
                    }
                    Ok(None) => break Error::Protocol("rpc stream closed"),
                    Err(error) => break error,
                }
            };
            closed.store(true, Ordering::SeqCst);
            pending.fail_all_with(&close_error);
        })
    }
}

impl<W> Drop for RequestDispatcher<W> {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        self.pending.fail_all("rpc client closed");
        self.read_task.abort();
    }
}
