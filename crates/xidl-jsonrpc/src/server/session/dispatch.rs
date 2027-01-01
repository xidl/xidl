use super::config::SessionErrorCallback;
use super::request::{ParsedRequest, RequestParser};
use super::response::ResponseCodec;
use crate::codec::Codec;
use crate::stream::{ServerBidiConfig, ServerBidiStream};
use crate::{Error, Handler, RpcResponse};
use futures_util::FutureExt;
use serde_json::Value;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};

/// Runs handler invocations (unary, batch, bidi) with unwind isolation and error reporting.
pub(super) struct SessionDispatch;

impl SessionDispatch {
    pub(super) fn notify_error(callback: Option<&SessionErrorCallback>, error: Error) {
        if let Some(callback) = callback {
            callback(error);
        }
    }

    pub(super) async fn invoke_unary<H>(
        handler: &H,
        request: ParsedRequest,
        on_error: Option<&SessionErrorCallback>,
    ) -> RpcResponse
    where
        H: Handler,
    {
        let outcome = AssertUnwindSafe(handler.handle(&request.method, request.params))
            .catch_unwind()
            .await;
        match outcome {
            Ok(Ok(value)) => ResponseCodec::success(request.id, value),
            Ok(Err(error)) => ResponseCodec::handler_error(request.id, error),
            Err(_) => {
                Self::notify_error(on_error, Error::Protocol("server handler panicked"));
                ResponseCodec::internal_error(request.id, "internal server error")
            }
        }
    }

    pub(super) async fn process_batch<H>(
        handler: Arc<H>,
        items: Vec<Value>,
        on_error: Option<&SessionErrorCallback>,
    ) -> Vec<RpcResponse>
    where
        H: Handler,
    {
        let mut responses = Vec::with_capacity(items.len());
        for item in items {
            let request = match RequestParser::parse(item) {
                Ok(request) => request,
                Err(invalid) => {
                    responses.push(ResponseCodec::wire_error(
                        invalid.id,
                        Error::Protocol(invalid.reason),
                    ));
                    continue;
                }
            };
            if handler.accepts_bidi(&request.method) {
                if request.id.is_some() {
                    responses.push(ResponseCodec::wire_error(
                        request.id,
                        Error::Protocol("bidi method not allowed in batch"),
                    ));
                }
                continue;
            }
            let response = Self::invoke_unary(&*handler, request, on_error).await;
            if response.id.is_some() {
                responses.push(response);
            }
        }
        responses
    }

    pub(super) async fn validate_bidi<H>(
        handler: &H,
        request: &ParsedRequest,
        on_error: Option<&SessionErrorCallback>,
    ) -> Option<RpcResponse>
    where
        H: Handler,
    {
        let validation = AssertUnwindSafe(handler.validate_bidi(&request.method, &request.params))
            .catch_unwind()
            .await;
        match validation {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(ResponseCodec::handler_error(request.id.clone(), error)),
            Err(_) => {
                Self::notify_error(on_error, Error::Protocol("server bidi validator panicked"));
                Some(ResponseCodec::internal_error(
                    request.id.clone(),
                    "internal server error",
                ))
            }
        }
    }

    pub(super) async fn run_bidi<RW, H>(
        handler: &H,
        request: ParsedRequest,
        stream: RW,
        context: BidiRunContext<'_>,
    ) -> Result<(), Error>
    where
        H: Handler,
        RW: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let codec = context.config.codec;
        let write_timeout = context.config.write_timeout;
        let shutdown = context.config.shutdown.clone();
        let (bidi, shared_writer) = ServerBidiStream::open(stream, context.config);
        let outcome = AssertUnwindSafe(handler.handle_bidi(&request.method, request.params, bidi))
            .catch_unwind()
            .await;
        match outcome {
            Ok(Ok(())) => Ok(()),
            Ok(Err(Error::Protocol("server shutting down")))
                if shutdown.as_ref().is_some_and(|rx| *rx.borrow()) =>
            {
                Ok(())
            }
            Ok(Err(err)) => Err(err),
            Err(_) => {
                Self::notify_error(
                    context.on_error,
                    Error::Protocol("server bidi handler panicked"),
                );
                shared_writer.send_panic_error(codec, write_timeout).await;
                Ok(())
            }
        }
    }
}

pub(super) struct BidiRunContext<'a> {
    pub(super) config: ServerBidiConfig,
    pub(super) on_error: Option<&'a SessionErrorCallback>,
}

impl<'a> BidiRunContext<'a> {
    pub(super) fn new(
        codec: Codec,
        write_timeout: Option<Duration>,
        shutdown: Option<tokio::sync::watch::Receiver<bool>>,
        on_error: Option<&'a SessionErrorCallback>,
    ) -> Self {
        Self {
            config: ServerBidiConfig {
                codec,
                write_timeout,
                shutdown,
            },
            on_error,
        }
    }
}
