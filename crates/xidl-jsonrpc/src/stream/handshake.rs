use super::error_frame::StreamErrorFrame;
use super::writer::ShutdownSignal;
use super::{Reader, StreamOptions, boxed};
use crate::codec::Codec;
use crate::{Error, JSONRPC_VERSION, RpcRequest, RpcResponse};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncRead, AsyncWrite, BufReader, ReadHalf, WriteHalf};
use tokio::sync::watch;

/// Parameters sent in the opening stream handshake request.
pub(super) struct HandshakeRequest<'a> {
    method: &'a str,
    params: Value,
}

impl<'a> HandshakeRequest<'a> {
    pub(super) fn new(method: &'a str, params: Value) -> Self {
        Self { method, params }
    }
}

/// Performs the client-side JSON-RPC stream handshake with optional deadline enforcement.
pub(super) struct StreamHandshake;

impl StreamHandshake {
    pub(super) async fn exchange<S>(
        mut io: S,
        request: HandshakeRequest<'_>,
        options: StreamOptions,
    ) -> Result<(BufReader<ReadHalf<S>>, WriteHalf<S>), Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let codec = options.codec();
        let deadline = options
            .handshake_timeout()
            .and_then(|timeout| tokio::time::Instant::now().checked_add(timeout));

        let write_fut = Self::write_request(&mut io, request.method, request.params, codec);
        match deadline {
            Some(deadline) => tokio::time::timeout_at(deadline, write_fut)
                .await
                .map_err(|_| Error::RequestTimeout)??,
            None => write_fut.await?,
        }

        let (read_half, write_half) = tokio::io::split(io);
        let mut reader = BufReader::new(read_half);
        let read_fut = Self::read_ack(&mut reader, codec);
        match deadline {
            Some(deadline) => tokio::time::timeout_at(deadline, read_fut)
                .await
                .map_err(|_| Error::RequestTimeout)??,
            None => read_fut.await?,
        }
        Ok((reader, write_half))
    }

    async fn write_request<W>(
        writer: &mut W,
        method: &str,
        params: Value,
        codec: Codec,
    ) -> Result<(), Error>
    where
        W: AsyncWrite + Unpin,
    {
        let request = RpcRequest {
            jsonrpc: JSONRPC_VERSION,
            id: 1,
            method,
            params,
        };
        codec.write(writer, &request).await
    }

    async fn read_ack<R>(reader: &mut R, codec: Codec) -> Result<(), Error>
    where
        R: AsyncBufRead + Unpin,
    {
        let Some(response) = codec.read::<_, RpcResponse>(reader).await? else {
            return Err(Error::Protocol("missing stream handshake response"));
        };
        let response_id = response.id.clone();
        response.into_result()?;
        if response_id.as_ref() != Some(&Value::from(1u64)) {
            return Err(Error::Protocol("unexpected stream handshake id"));
        }
        Ok(())
    }
}

/// Builds value and server-stream readers backed by a codec and optional shutdown signal.
pub(super) struct StreamReaderFactory;

impl StreamReaderFactory {
    pub(super) fn value_reader<R>(
        mut reader: R,
        codec: Codec,
        shutdown: Option<watch::Receiver<bool>>,
    ) -> Reader<'static, Value>
    where
        R: AsyncBufRead + Unpin + Send + 'static,
    {
        let reader_stream = boxed(async_stream::try_stream! {
            let mut signal = ShutdownSignal::new(shutdown);
            loop {
                if signal.is_triggered() {
                    break;
                }
                let next = tokio::select! {
                    biased;
                    _ = signal.wait() => None,
                    item = codec.read::<_, Value>(&mut reader) => Some(item),
                };
                let Some(result) = next else {
                    break;
                };
                let Some(value) = result? else {
                    break;
                };
                yield value;
            }
        });
        Reader::new(reader_stream)
    }

    pub(super) fn server_stream_reader<R>(mut reader: R, codec: Codec) -> Reader<'static, Value>
    where
        R: AsyncBufRead + Unpin + Send + 'static,
    {
        let reader_stream = boxed(async_stream::try_stream! {
            loop {
                let Some(value) = codec.read::<_, Value>(&mut reader).await? else {
                    break;
                };
                if let Some(error) = StreamErrorFrame::decode(&value) {
                    Err(error)?;
                }
                yield value;
            }
        });
        Reader::new(reader_stream)
    }
}
