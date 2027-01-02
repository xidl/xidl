use super::error_frame::{AbortOnDrop, StreamErrorFrame};
use crate::Error;
use crate::codec::Codec;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncWrite, AsyncWriteExt, BufWriter};
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;

/// Watch-channel shutdown helper shared by stream readers and writers.
pub(super) struct ShutdownSignal {
    rx: Option<watch::Receiver<bool>>,
}

impl ShutdownSignal {
    pub(super) fn new(rx: Option<watch::Receiver<bool>>) -> Self {
        Self { rx }
    }

    pub(super) fn is_triggered(&self) -> bool {
        self.rx.as_ref().is_some_and(|rx| *rx.borrow())
    }

    /// Resolves once the watch channel reports `true` or closes; pends forever when unset.
    pub(super) async fn wait(&mut self) {
        let Some(rx) = self.rx.as_mut() else {
            std::future::pending::<()>().await;
            return;
        };
        if *rx.borrow() {
            return;
        }
        while rx.changed().await.is_ok() {
            if *rx.borrow() {
                return;
            }
        }
    }
}

/// Shared terminal error recorded by a background stream writer task before closing its channel.
#[derive(Clone, Default)]
pub(super) struct WriterErrorState {
    error: Arc<std::sync::Mutex<Option<Error>>>,
}

impl WriterErrorState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn set(&self, error: &Error) {
        if let Ok(mut guard) = self.error.lock()
            && guard.is_none()
        {
            *guard = Some(error.clone_for_broadcast());
        }
    }

    pub(super) fn overwrite(&self, error: &Error) {
        if let Ok(mut guard) = self.error.lock() {
            *guard = Some(error.clone_for_broadcast());
        }
    }

    pub(super) fn get(&self) -> Option<Error> {
        self.error
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(Error::clone_for_broadcast))
    }
}

/// Configuration for a background stream writer task.
pub(super) struct WriterTaskConfig {
    pub(super) codec: Codec,
    pub(super) write_timeout: Option<Duration>,
    pub(super) shutdown: Option<watch::Receiver<bool>>,
}

/// Synchronized write-half handle shared with server sessions for panic error reporting.
pub(crate) struct SharedStreamWriter<W> {
    inner: Arc<Mutex<Option<BufWriter<W>>>>,
}

impl<W> Clone for SharedStreamWriter<W> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<W> SharedStreamWriter<W>
where
    W: AsyncWrite + Unpin + Send + 'static,
{
    pub(super) fn new(write_half: W) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Some(BufWriter::new(write_half)))),
        }
    }

    pub(super) async fn write_frame(
        &self,
        frame: &[u8],
        write_timeout: Option<Duration>,
    ) -> Result<(), Error> {
        let write_fut = async {
            let mut guard = self.inner.lock().await;
            let writer = guard
                .as_mut()
                .ok_or(Error::Protocol("stream writer is closed"))?;
            writer.write_all(frame).await?;
            writer.flush().await?;
            Ok::<(), Error>(())
        };
        match write_timeout {
            Some(timeout) => tokio::time::timeout(timeout, write_fut)
                .await
                .map_err(|_| {
                    Error::Io(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "stream write timeout elapsed",
                    ))
                })?,
            None => write_fut.await,
        }
    }

    pub(super) async fn shutdown(&self, write_timeout: Option<Duration>) -> Result<(), Error> {
        let shutdown_fut = async {
            let writer = self.inner.lock().await.take();
            if let Some(mut writer) = writer {
                writer.flush().await?;
                writer.shutdown().await?;
            }
            Ok::<(), Error>(())
        };
        match write_timeout {
            Some(timeout) => tokio::time::timeout(timeout, shutdown_fut)
                .await
                .map_err(|_| {
                    Error::Io(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "stream shutdown timeout elapsed",
                    ))
                })?,
            None => shutdown_fut.await,
        }
    }

    /// Writes a terminal internal-error stream frame when a server bidi handler panics.
    pub(crate) async fn send_panic_error(&self, codec: Codec, write_timeout: Option<Duration>) {
        let frame = StreamErrorFrame::encode(Error::internal_error("internal server error"));
        let Ok(encoded) = codec.encode(&frame) else {
            return;
        };
        let _ = self.write_frame(&encoded, write_timeout).await;
        let _ = self.shutdown(write_timeout).await;
    }
}

/// Spawns and drives the background writer loop for outbound stream frames.
pub(super) struct StreamWriterTask;

impl StreamWriterTask {
    pub(super) fn spawn<W>(
        write_half: W,
        config: WriterTaskConfig,
    ) -> (ClientStreamWriter<Value, ()>, SharedStreamWriter<W>)
    where
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<Result<Value, Error>>(32);
        let error_state = WriterErrorState::new();
        let shared = SharedStreamWriter::new(write_half);
        let task_shared = shared.clone();
        let task_error = error_state.clone();
        let writer_task = tokio::spawn(Self::run(rx, task_shared, config, task_error));
        (
            ClientStreamWriter::with_error_state(tx, writer_task, error_state),
            shared,
        )
    }

    pub(super) async fn run<W>(
        mut rx: mpsc::Receiver<Result<Value, Error>>,
        shared: SharedStreamWriter<W>,
        config: WriterTaskConfig,
        error_state: WriterErrorState,
    ) -> Result<(), Error>
    where
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let mut shutdown = ShutdownSignal::new(config.shutdown);
        let outcome = loop {
            tokio::select! {
                biased;
                _ = shutdown.wait() => {
                    error_state.set(&Error::Protocol("server shutting down"));
                    let _ = shared.shutdown(config.write_timeout).await;
                    break Ok(());
                }
                item = rx.recv() => {
                    let Some(item) = item else {
                        break shared.shutdown(config.write_timeout).await;
                    };
                    let value = match item {
                        Ok(value) => value,
                        Err(err) => break Err(err),
                    };
                    let frame = match config.codec.encode(&value) {
                        Ok(frame) => frame,
                        Err(err) => break Err(err),
                    };
                    tokio::select! {
                        biased;
                        _ = shutdown.wait() => {
                            error_state.set(&Error::Protocol("server shutting down"));
                            break Ok(());
                        }
                        res = shared.write_frame(&frame, config.write_timeout) => {
                            if let Err(err) = res {
                                break Err(err);
                            }
                        }
                    }
                }
            }
        };
        if let Err(ref err) = outcome {
            error_state.set(err);
        }
        drop(rx);
        outcome
    }
}

/// Serializes client stream writes and tracks the stream response task.
pub struct ClientStreamWriter<T, R> {
    tx: Option<mpsc::Sender<Result<T, Error>>>,
    pub(super) response: Option<JoinHandle<Result<R, Error>>>,
    error_state: Option<WriterErrorState>,
}

impl<T, R> ClientStreamWriter<T, R> {
    /// Creates a writer from a channel sender and response task.
    pub fn new(tx: mpsc::Sender<Result<T, Error>>, response: JoinHandle<Result<R, Error>>) -> Self {
        Self {
            tx: Some(tx),
            response: Some(response),
            error_state: None,
        }
    }

    pub(super) fn with_error_state(
        tx: mpsc::Sender<Result<T, Error>>,
        response: JoinHandle<Result<R, Error>>,
        error_state: WriterErrorState,
    ) -> Self {
        Self {
            tx: Some(tx),
            response: Some(response),
            error_state: Some(error_state),
        }
    }

    fn terminal_error(&self) -> Option<Error> {
        self.error_state.as_ref().and_then(WriterErrorState::get)
    }

    /// Sends one item to the stream writer task.
    pub async fn write(&mut self, item: T) -> Result<(), Error> {
        if let Some(error) = self.terminal_error() {
            return Err(error);
        }
        let tx = self
            .tx
            .as_mut()
            .ok_or(Error::Protocol("stream writer is already closed"))?;
        if tx.send(Ok(item)).await.is_err() {
            if let Some(error) = self.terminal_error() {
                return Err(error);
            }
            return Err(Error::Protocol("stream writer is closed"));
        }
        Ok(())
    }

    /// Closes the write side and awaits the stream response task.
    pub async fn close(mut self) -> Result<R, Error> {
        let _ = self.tx.take();
        let response = self
            .response
            .take()
            .ok_or(Error::Protocol("stream writer is already closed"))?;
        response
            .await
            .map_err(|_| Error::Protocol("stream response task failed"))?
    }

    /// Closes the write side and aborts the response task.
    pub async fn cancel(mut self) -> Result<(), Error> {
        let _ = self.tx.take();
        if let Some(response) = self.response.take() {
            response.abort();
        }
        Ok(())
    }

    /// Transforms the final response value returned when this writer is closed.
    pub fn map_response<R2, F>(mut self, map: F) -> ClientStreamWriter<T, R2>
    where
        R: Send + 'static,
        R2: Send + 'static,
        F: FnOnce(R) -> Result<R2, Error> + Send + 'static,
    {
        let tx = self.tx.take();
        let error_state = self.error_state.take();
        let response = self.response.take().map(|handle| {
            let inner_abort = handle.abort_handle();
            tokio::spawn(async move {
                let _abort_guard = AbortOnDrop(inner_abort);
                let value = handle
                    .await
                    .map_err(|_| Error::Protocol("stream response task failed"))??;
                map(value)
            })
        });
        ClientStreamWriter {
            tx,
            response,
            error_state,
        }
    }
}

impl<T, R> Drop for ClientStreamWriter<T, R> {
    fn drop(&mut self) {
        let _ = self.tx.take();
        if let Some(response) = self.response.take() {
            response.abort();
        }
    }
}
