use crate::transport::Listener;
use crate::{Error, Handler};
use serde_json::Value;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::{Mutex, Notify, Semaphore, mpsc};
use tokio::task::JoinHandle;

pub(super) struct StubHandler;

#[async_trait::async_trait]
impl Handler for StubHandler {
    async fn handle(&self, _method: &str, _params: Value) -> Result<Value, Error> {
        Ok(Value::Null)
    }
}

pub(super) struct BlockingHandler {
    entered: mpsc::Sender<()>,
    release: Arc<Semaphore>,
    active: Arc<AtomicUsize>,
}

impl BlockingHandler {
    pub(super) fn new(
        entered: mpsc::Sender<()>,
        release: Arc<Semaphore>,
        active: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            entered,
            release,
            active,
        }
    }
}

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait::async_trait]
impl Handler for BlockingHandler {
    async fn handle(&self, _method: &str, _params: Value) -> Result<Value, Error> {
        self.active.fetch_add(1, Ordering::SeqCst);
        let _guard = ActiveGuard(Arc::clone(&self.active));
        let _ = self.entered.send(()).await;
        let permit = self.release.acquire().await.expect("release semaphore");
        permit.forget();
        Ok(Value::Null)
    }
}

pub(super) struct BrokenPipeListener;

#[async_trait::async_trait]
impl Listener for BrokenPipeListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(
        Box<dyn crate::transport::Stream + Unpin + Send + 'static>,
        SocketAddr,
    )> {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "listener closed",
        ))
    }

    fn endpoint(&self) -> Option<String> {
        Some("inproc://broken".to_string())
    }
}

pub(super) struct SingleAcceptListener {
    pub(super) accepted: Mutex<bool>,
    pub(super) client_task: Arc<Mutex<Option<JoinHandle<()>>>>,
}

#[async_trait::async_trait]
impl Listener for SingleAcceptListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(
        Box<dyn crate::transport::Stream + Unpin + Send + 'static>,
        SocketAddr,
    )> {
        let mut accepted = self.accepted.lock().await;
        if *accepted {
            return Err(std::io::Error::other("accept failed"));
        }
        *accepted = true;

        let (client, server) = tokio::io::duplex(128);
        let handle = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};

            let mut client = client;
            client
                .write_all(br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
                .await
                .unwrap();
            client.write_all(b"\n").await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0_u8; 64];
            loop {
                let n = client.read(&mut chunk).await.unwrap();
                assert!(n > 0, "unexpected EOF while awaiting response");
                buf.extend_from_slice(&chunk[..n]);
                if buf.ends_with(b"\n") {
                    break;
                }
            }
            assert_eq!(buf, b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n");
        });
        *self.client_task.lock().await = Some(handle);

        Ok((Box::new(server), SocketAddr::from(([127, 0, 0, 1], 0))))
    }
}

struct ReadErrorStream {
    attempted: Arc<Notify>,
}

impl tokio::io::AsyncRead for ReadErrorStream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
        _buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.attempted.notify_one();
        std::task::Poll::Ready(Err(std::io::Error::other("read failed")))
    }
}

impl tokio::io::AsyncWrite for ReadErrorStream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
        _buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::task::Poll::Ready(Err(std::io::Error::other("write failed")))
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
}

pub(super) struct ReadErrorListener {
    pub(super) attempted: Arc<Notify>,
    pub(super) accepted: Mutex<bool>,
}

#[async_trait::async_trait]
impl Listener for ReadErrorListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(
        Box<dyn crate::transport::Stream + Unpin + Send + 'static>,
        SocketAddr,
    )> {
        let mut accepted = self.accepted.lock().await;
        if *accepted {
            // Wait until the first session has attempted its failing read so
            // its error is reported before this accept fails.
            self.attempted.notified().await;
            return Err(std::io::Error::other("accept failed"));
        }
        *accepted = true;

        Ok((
            Box::new(ReadErrorStream {
                attempted: self.attempted.clone(),
            }),
            SocketAddr::from(([127, 0, 0, 1], 0)),
        ))
    }
}

pub(super) struct CountingReadStream<S> {
    inner: S,
    frames_tx: mpsc::Sender<()>,
}

impl<S> CountingReadStream<S> {
    pub(super) fn new(inner: S, frames_tx: mpsc::Sender<()>) -> Self {
        Self { inner, frames_tx }
    }
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for CountingReadStream<S> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let poll = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        if let std::task::Poll::Ready(Ok(())) = &poll {
            for &byte in &buf.filled()[before..] {
                if byte == b'\n' {
                    let _ = self.frames_tx.try_send(());
                }
            }
        }
        poll
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for CountingReadStream<S> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

pub(super) struct StreamQueueListener {
    streams: Mutex<std::collections::VecDeque<Box<dyn crate::transport::Stream + Unpin + Send>>>,
}

impl StreamQueueListener {
    pub(super) fn new(
        streams: Vec<Box<dyn crate::transport::Stream + Unpin + Send + 'static>>,
    ) -> Self {
        Self {
            streams: Mutex::new(streams.into()),
        }
    }
}

#[async_trait::async_trait]
impl Listener for StreamQueueListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(
        Box<dyn crate::transport::Stream + Unpin + Send + 'static>,
        SocketAddr,
    )> {
        self.streams
            .lock()
            .await
            .pop_front()
            .map(|stream| (stream, SocketAddr::from(([127, 0, 0, 1], 0))))
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "queue drained"))
    }
}
