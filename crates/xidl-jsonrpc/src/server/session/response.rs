use crate::codec::Codec;
use crate::{Error, ErrorCode, JSONRPC_VERSION, RpcError, RpcResponse};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncWrite, AsyncWriteExt, BufWriter, WriteHalf};
use tokio::sync::Mutex;

pub(super) struct ResponseCodec;

impl ResponseCodec {
    pub(super) fn success(id: Option<Value>, result: Value) -> RpcResponse {
        RpcResponse {
            jsonrpc: Some(JSONRPC_VERSION.to_string()),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub(super) fn wire_error(id: Option<Value>, error: Error) -> RpcResponse {
        RpcResponse {
            jsonrpc: Some(JSONRPC_VERSION.to_string()),
            id: Some(id.unwrap_or(Value::Null)),
            result: None,
            error: Some(RpcError::from_wire_error(error)),
        }
    }

    pub(super) fn handler_error(id: Option<Value>, error: Error) -> RpcResponse {
        RpcResponse {
            jsonrpc: Some(JSONRPC_VERSION.to_string()),
            id,
            result: None,
            error: Some(RpcError::from_handler_error(error)),
        }
    }

    pub(super) fn internal_error(id: Option<Value>, message: impl Into<String>) -> RpcResponse {
        RpcResponse {
            jsonrpc: Some(JSONRPC_VERSION.to_string()),
            id,
            result: None,
            error: Some(RpcError {
                code: ErrorCode::InternalError.code(),
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// Encodes and writes outbound JSON-RPC responses with oversized-frame fallback and timeouts.
pub(super) struct ResponseWriter;

impl ResponseWriter {
    pub(super) async fn write_response<RW>(
        stream: &Arc<Mutex<BufWriter<WriteHalf<RW>>>>,
        codec: Codec,
        write_timeout: Option<Duration>,
        response: RpcResponse,
    ) -> Result<(), Error>
    where
        RW: AsyncWrite + Unpin + Send + 'static,
    {
        let frame = match codec.encode(&response) {
            Ok(frame) => frame,
            Err(Error::FrameTooLarge { .. }) => {
                let fallback = ResponseCodec::internal_error(
                    Some(response.id.unwrap_or(Value::Null)),
                    "response exceeds maximum frame length",
                );
                codec.encode(&fallback)?
            }
            Err(Error::Json(_) | Error::Msgpack(_)) => {
                let fallback = ResponseCodec::internal_error(
                    Some(response.id.unwrap_or(Value::Null)),
                    "failed to encode response",
                );
                codec.encode(&fallback)?
            }
            Err(err) => return Err(err),
        };
        Self::write_encoded(stream, &frame, write_timeout).await
    }

    pub(super) async fn write_batch<RW>(
        stream: &Arc<Mutex<BufWriter<WriteHalf<RW>>>>,
        codec: Codec,
        write_timeout: Option<Duration>,
        responses: Vec<RpcResponse>,
    ) -> Result<(), Error>
    where
        RW: AsyncWrite + Unpin + Send + 'static,
    {
        let frame = match codec.encode(&responses) {
            Ok(frame) => frame,
            Err(Error::FrameTooLarge { .. }) => {
                let fallback_batch: Vec<RpcResponse> = responses
                    .into_iter()
                    .map(|item| {
                        ResponseCodec::internal_error(
                            Some(item.id.unwrap_or(Value::Null)),
                            "response exceeds maximum frame length",
                        )
                    })
                    .collect();
                match codec.encode(&fallback_batch) {
                    Ok(frame) => frame,
                    Err(Error::FrameTooLarge { .. }) => {
                        let single = ResponseCodec::internal_error(
                            Some(Value::Null),
                            "response exceeds maximum frame length",
                        );
                        codec.encode(&single)?
                    }
                    Err(err) => return Err(err),
                }
            }
            Err(Error::Json(_) | Error::Msgpack(_)) => {
                let single =
                    ResponseCodec::internal_error(Some(Value::Null), "failed to encode response");
                codec.encode(&single)?
            }
            Err(err) => return Err(err),
        };
        Self::write_encoded(stream, &frame, write_timeout).await
    }

    async fn write_encoded<RW>(
        stream: &Arc<Mutex<BufWriter<WriteHalf<RW>>>>,
        frame: &[u8],
        write_timeout: Option<Duration>,
    ) -> Result<(), Error>
    where
        RW: AsyncWrite + Unpin + Send + 'static,
    {
        let write_fut = async {
            let mut guard = stream.lock().await;
            guard.write_all(frame).await?;
            guard.flush().await?;
            Ok::<(), Error>(())
        };
        match write_timeout {
            Some(timeout) => tokio::time::timeout(timeout, write_fut)
                .await
                .map_err(|_| {
                    Error::Io(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "server session write timeout elapsed",
                    ))
                })?,
            None => write_fut.await,
        }
    }
}
