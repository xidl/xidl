use super::error_frame::{AbortOnDrop, StreamErrorFrame};
use super::handshake::{HandshakeRequest, StreamHandshake};
use super::writer::{SharedStreamWriter, StreamWriterTask, WriterErrorState, WriterTaskConfig};
use super::{ClientStreamWriter, DuplexStream, Reader, StreamOptions, boxed};
use crate::Error;
use futures_core::Stream;
use futures_util::StreamExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;

impl<'a> Reader<'a, Value> {
    /// Decodes each JSON value yielded by this reader into `T`.
    pub fn decode_json<T>(self) -> Reader<'a, T>
    where
        T: DeserializeOwned + Send + 'a,
    {
        let stream = self
            .into_inner()
            .map(|item| item.and_then(|value| serde_json::from_value(value).map_err(Error::from)));
        Reader::new(boxed(stream))
    }
}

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

    /// Streams serialized items from `source` to the peer until completion,
    /// client disconnect, or server shutdown, dropping `source` promptly.
    pub async fn write_stream<S, T>(mut self, mut source: S) -> Result<(), Error>
    where
        S: Stream<Item = Result<T, Error>> + Unpin,
        T: Serialize,
    {
        let shutdown = self.wait_shutdown();
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                biased;
                _ = &mut shutdown => {
                    drop(source);
                    return self.close().await;
                }
                peer = self.reader.read() => {
                    match peer {
                        None | Some(Err(_)) => {
                            drop(source);
                            return self.cancel().await;
                        }
                        Some(Ok(_)) => continue,
                    }
                }
                item = source.next() => {
                    match item {
                        Some(Ok(value)) => {
                            let wire = serde_json::to_value(value)?;
                            if let Err(err) = self.writer.write(wire).await {
                                drop(source);
                                if self.is_shutting_down() {
                                    return Ok(());
                                }
                                return Err(err);
                            }
                        }
                        Some(Err(err)) => {
                            drop(source);
                            return self.write_error(err).await;
                        }
                        None => {
                            drop(source);
                            return self.close().await;
                        }
                    }
                }
            }
        }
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
        Self::open_with_options(io, method, StreamOptions::new()).await
    }

    /// Opens a client-streaming call using length-prefixed MessagePack framing.
    #[cfg(feature = "msgpack")]
    pub async fn open_msgpack<S>(io: S, method: &str) -> Result<Self, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Self::open_with_options(io, method, StreamOptions::new().with_msgpack()).await
    }

    pub(super) async fn open_with_options<S>(
        io: S,
        method: &str,
        options: StreamOptions,
    ) -> Result<Self, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let codec = options.codec();
        let (mut reader, write_half) =
            StreamHandshake::exchange(io, HandshakeRequest::new(method, Value::Null), options)
                .await?;

        let (tx, rx) = mpsc::channel::<Result<Value, Error>>(32);
        let error_state = WriterErrorState::new();
        let shared = SharedStreamWriter::new(write_half);
        let config = WriterTaskConfig {
            codec,
            write_timeout: options.write_timeout(),
            shutdown: None,
        };
        let writer_task = tokio::spawn(StreamWriterTask::run(
            rx,
            shared,
            config,
            error_state.clone(),
        ));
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
        Ok(Self::with_error_state(tx, response_task, error_state))
    }
}
