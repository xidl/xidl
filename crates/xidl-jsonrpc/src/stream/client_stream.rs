use super::error_frame::{AbortOnDrop, StreamErrorFrame};
use super::{ClientStreamWriter, DuplexStream, read_handshake, write_request_line};
use crate::Error;
use crate::codec::Codec;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::mpsc;

impl ClientStreamWriter<Value, ()> {
    /// Writes a terminal stream error frame and closes the outbound stream.
    pub async fn write_error(mut self, error: Error) -> Result<(), Error> {
        self.write(StreamErrorFrame::encode(error)).await?;
        self.close().await
    }
}

impl DuplexStream<Value, Value> {
    /// Writes a terminal stream error frame and closes the outbound half.
    pub async fn write_error(self, error: Error) -> Result<(), Error> {
        self.writer.write_error(error).await
    }
}

impl ClientStreamWriter<Value, Value> {
    /// Opens a client-streaming call using newline-delimited JSON framing.
    ///
    /// Waits for the server handshake acknowledgement before returning the
    /// writer, tracks the background write task alongside the response reader,
    /// and enforces the crate's frame limits.
    pub async fn open_json<S>(io: S, method: &str) -> Result<Self, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Self::open_with_codec(io, method, Codec::json()).await
    }

    /// Opens a client-streaming call using length-prefixed MessagePack framing.
    #[cfg(feature = "msgpack")]
    pub async fn open_msgpack<S>(io: S, method: &str) -> Result<Self, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Self::open_with_codec(io, method, Codec::msgpack()).await
    }

    pub(super) async fn open_with_codec<S>(
        mut io: S,
        method: &str,
        codec: Codec,
    ) -> Result<Self, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        write_request_line(&mut io, method, Value::Null, codec).await?;
        let (read_half, write_half) = tokio::io::split(io);
        let mut reader = BufReader::new(read_half);
        read_handshake(&mut reader, codec).await?;

        let (tx, mut rx) = mpsc::channel::<Result<Value, Error>>(32);
        let writer_task = tokio::spawn(async move {
            let mut writer = BufWriter::new(write_half);
            while let Some(item) = rx.recv().await {
                let value = item?;
                codec.write(&mut writer, &value).await?;
            }
            writer.shutdown().await?;
            Ok::<(), Error>(())
        });
        let writer_abort = writer_task.abort_handle();
        let response_task = tokio::spawn(async move {
            let _abort_guard = AbortOnDrop(writer_abort);
            let write_outcome = match writer_task.await {
                Ok(outcome) => outcome,
                Err(_) => Err(Error::Protocol("stream writer task failed")),
            };
            match codec.read::<_, Value>(&mut reader).await? {
                Some(value) => {
                    if let Some(error) = StreamErrorFrame::decode(&value) {
                        return Err(error);
                    }
                    write_outcome?;
                    Ok(value)
                }
                None => {
                    write_outcome?;
                    Err(Error::Protocol("missing stream response"))
                }
            }
        });
        Ok(Self::new(tx, response_task))
    }
}
