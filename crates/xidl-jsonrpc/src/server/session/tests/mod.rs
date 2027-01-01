use super::{DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION, ServerSession, SessionLimits};
use crate::codec::Codec;
use crate::stream::ReaderWriter;
use crate::{Error, Handler};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Semaphore;

mod batch;
mod handlers;
mod run;
mod validation;

const MAX_FRAME_LEN: usize = 4 * 1024 * 1024;

struct SessionFixture;

impl SessionFixture {
    fn json<RW, H>(stream: RW, handler: H) -> ServerSession<RW, H>
    where
        H: Handler + 'static,
        RW: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        ServerSession::with_limits(
            stream,
            handler,
            Codec::json(),
            SessionLimits::new(
                Arc::new(Semaphore::new(256)),
                DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION,
            ),
        )
    }
}

struct SessionHandler;

#[async_trait::async_trait]
impl Handler for SessionHandler {
    async fn handle(&self, method: &str, params: Value) -> Result<Value, Error> {
        match method {
            "ok" => Ok(json!({ "echo": params })),
            "rpc" => Err(Error::invalid_params("bad params")),
            "io" => Err(Error::Io(std::io::Error::other("disk"))),
            _ => Err(Error::method_not_found(method)),
        }
    }
    fn accepts_bidi(&self, method: &str) -> bool {
        method == "bidi"
    }
    async fn handle_bidi(
        &self,
        _method: &str,
        params: Value,
        mut stream: ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        stream.write(json!({ "stream": params })).await?;
        stream.close().await
    }
}

struct ErrorReader;

impl tokio::io::AsyncRead for ErrorReader {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
        _buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "read failure",
        )))
    }
}
