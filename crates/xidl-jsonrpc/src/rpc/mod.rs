//! Concurrent request/response correlation over a bidirectional stream.
//!
//! [`RpcClient`] multiplexes JSON-RPC requests over one [`ReaderWriter`]:
//! every `call` allocates a unique id, a background dispatch loop matches
//! incoming responses back to their pending request by id, and notifications
//! pushed by the peer without an id are delivered through a bounded channel.
//! Request ids start after the id reserved by the stream handshake.

use crate::stream::{ClientStreamWriter, Reader, ReaderWriter};
use crate::{DispatcherConfig, Error, RequestDispatcher, RpcReader, RpcWriter};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::{Mutex, mpsc};

/// Default time a request waits for its response before timing out.
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Default bounded capacity for server-pushed notifications.
const DEFAULT_NOTIFICATION_CAPACITY: usize = 256;

struct StreamWriter {
    writer: Mutex<Option<ClientStreamWriter<Value, ()>>>,
}

impl RpcWriter for StreamWriter {
    type Frame = Value;

    fn encode<T: Serialize>(&self, message: &T) -> Result<Self::Frame, Error> {
        serde_json::to_value(message).map_err(Error::from)
    }

    async fn write_frame(&self, frame: Self::Frame) -> Result<(), Error> {
        let mut guard = self.writer.lock().await;
        let writer = guard
            .as_mut()
            .ok_or(Error::Protocol("stream writer is already closed"))?;
        writer.write(frame).await
    }

    async fn close_writer(&self) -> Result<(), Error> {
        let writer = self.writer.lock().await.take();
        if let Some(writer) = writer {
            writer.close().await?;
        }
        Ok(())
    }
}

struct StreamReader {
    reader: Reader<'static, Value>,
}

impl RpcReader for StreamReader {
    async fn next_value(&mut self) -> Result<Option<Value>, Error> {
        match self.reader.read().await {
            Some(Ok(value)) => Ok(Some(value)),
            Some(Err(err)) => Err(err),
            None => Ok(None),
        }
    }
}

/// A concurrent JSON-RPC client multiplexing requests over one stream.
///
/// Requests and notifications share the underlying bidirectional stream. Each
/// in-flight request gets a unique id and its response is matched back by id;
/// server pushes without an id are delivered through the bounded notification
/// receiver returned by [`RpcClient::new`]. After the stream closes or the
/// client is dropped, every pending request fails immediately instead of
/// waiting for its timeout.
pub struct RpcClient {
    dispatcher: RequestDispatcher<StreamWriter>,
}

impl RpcClient {
    /// Creates a concurrent client over an established bidirectional stream.
    ///
    /// Returns the client and the receiver for server-pushed notifications.
    /// Requests that do not get a response within 30 seconds fail with
    /// [`Error::RequestTimeout`].
    pub fn new(session: ReaderWriter<Value, Value>) -> (Self, mpsc::Receiver<Value>) {
        Self::with_timeout(session, DEFAULT_REQUEST_TIMEOUT)
    }

    /// Creates a concurrent client with a custom per-request timeout.
    pub fn with_timeout(
        session: ReaderWriter<Value, Value>,
        request_timeout: Duration,
    ) -> (Self, mpsc::Receiver<Value>) {
        let (writer, reader) = session.into_parts();
        let (notifications_tx, notifications_rx) = mpsc::channel(DEFAULT_NOTIFICATION_CAPACITY);
        let config = DispatcherConfig {
            first_request_id: 2,
            request_timeout,
            write_error_message: "rpc stream write failed",
        };
        let dispatcher = RequestDispatcher::new(
            StreamWriter {
                writer: Mutex::new(Some(writer)),
            },
            StreamReader { reader },
            config,
            Some(notifications_tx),
        );
        (Self { dispatcher }, notifications_rx)
    }

    /// Sends a JSON-RPC request and awaits its correlated response.
    ///
    /// The future stays pending until the peer answers with a matching id, the
    /// per-request timeout elapses, or the stream closes and fails the request.
    pub async fn call<P, T>(&self, method: &str, params: P) -> Result<T, Error>
    where
        P: Serialize,
        T: DeserializeOwned,
    {
        self.dispatcher.call(method, params).await
    }

    /// Sends a fire-and-forget JSON-RPC notification.
    pub async fn notify<P>(&self, method: &str, params: P) -> Result<(), Error>
    where
        P: Serialize,
    {
        self.dispatcher.notify(method, params).await
    }

    /// Returns whether the client's underlying stream has been marked closed.
    pub fn is_closed(&self) -> bool {
        self.dispatcher.is_closed()
    }

    /// Closes the client gracefully, flushing any queued outbound messages.
    pub async fn close(&self) -> Result<(), Error> {
        self.dispatcher.close().await
    }
}

#[cfg(test)]
mod tests;
