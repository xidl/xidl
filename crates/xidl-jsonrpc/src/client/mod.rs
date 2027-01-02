#[cfg(test)]
mod tests;

use crate::codec::Codec;
use crate::transport::Stream;
use crate::{
    DispatcherConfig, Error, JSONRPC_VERSION, RequestDispatcher, RpcNotification, RpcReader,
    RpcRequest, RpcResponse, RpcWriter,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::marker::PhantomData;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader, BufStream, BufWriter, ReadHalf, WriteHalf};
use tokio::sync::Mutex;

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// A simple JSON-RPC client that preserves the caller-owned stream lifetime.
pub struct Client<S> {
    stream: BufStream<S>,
    next_id: u64,
    codec: Codec,
}

impl<S> Client<S>
where
    S: Stream + Unpin,
{
    /// Creates a client using newline-delimited JSON framing.
    pub fn new(stream: S) -> Self {
        Self::with_codec(stream, Codec::json())
    }

    /// Creates a client using length-prefixed MessagePack framing.
    #[cfg(feature = "msgpack")]
    pub fn new_msgpack(stream: S) -> Self {
        Self::with_codec(stream, Codec::msgpack())
    }

    /// Sets the maximum wire-frame payload size, in bytes, accepted and emitted by this client.
    pub fn with_max_frame_len(mut self, max_frame_len: usize) -> Self {
        self.codec = self.codec.with_max_frame_len(max_frame_len);
        self
    }

    fn with_codec(stream: S, codec: Codec) -> Self {
        Self {
            stream: BufStream::new(stream),
            next_id: 1,
            codec,
        }
    }

    /// Sends a request and awaits its matching response.
    pub async fn call<P, T>(&mut self, method: &str, params: P) -> Result<T, Error>
    where
        P: Serialize,
        T: DeserializeOwned,
    {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);

        let request = RpcRequest {
            jsonrpc: JSONRPC_VERSION,
            id,
            method,
            params,
        };
        self.codec.write(&mut self.stream, &request).await?;

        loop {
            let Some(value) = self.codec.read::<_, Value>(&mut self.stream).await? else {
                return Err(Error::Protocol("no response"));
            };
            if Self::is_notification(&value) {
                continue;
            }
            let response: RpcResponse = serde_json::from_value(value)?;
            response.validate()?;
            if response.id.as_ref() == Some(&Value::Null) && response.error.is_some() {
                return Err(response
                    .into_result()
                    .err()
                    .unwrap_or(Error::Protocol("unexpected JSON-RPC id")));
            }
            if response.id.as_ref() != Some(&Value::from(id)) {
                return Err(Error::Protocol("unexpected JSON-RPC id"));
            }
            return Ok(serde_json::from_value(response.into_result()?)?);
        }
    }

    /// Sends a fire-and-forget JSON-RPC notification.
    pub async fn notify<P>(&mut self, method: &str, params: P) -> Result<(), Error>
    where
        P: Serialize,
    {
        let notification = RpcNotification {
            jsonrpc: JSONRPC_VERSION,
            method,
            params,
        };
        self.codec.write(&mut self.stream, &notification).await
    }

    fn is_notification(value: &Value) -> bool {
        value.is_object()
            && value.get("jsonrpc").and_then(Value::as_str) == Some(JSONRPC_VERSION)
            && value.get("id").is_none()
            && value.get("method").and_then(Value::as_str).is_some()
    }
}

struct CodecWriter<S> {
    writer: Mutex<Option<BufWriter<WriteHalf<S>>>>,
    codec: Codec,
}

impl<S> RpcWriter for CodecWriter<S>
where
    S: Stream + Unpin + Send + 'static,
{
    type Frame = Vec<u8>;

    fn encode<T: Serialize>(&self, message: &T) -> Result<Self::Frame, Error> {
        self.codec.encode(message)
    }

    async fn write_frame(&self, frame: Self::Frame) -> Result<(), Error> {
        let mut guard = self.writer.lock().await;
        let writer = guard.as_mut().ok_or(Error::Protocol("rpc client closed"))?;
        writer.write_all(&frame).await?;
        writer.flush().await?;
        Ok(())
    }

    async fn close_writer(&self) -> Result<(), Error> {
        let writer = self.writer.lock().await.take();
        if let Some(mut writer) = writer {
            writer.flush().await?;
            writer.shutdown().await?;
        }
        Ok(())
    }
}

struct CodecReader<S> {
    reader: BufReader<ReadHalf<S>>,
    codec: Codec,
}

impl<S> RpcReader for CodecReader<S>
where
    S: Stream + Unpin + Send + 'static,
{
    async fn next_value(&mut self) -> Result<Option<Value>, Error> {
        self.codec.read(&mut self.reader).await
    }
}

/// Builder for configuring a [`ConcurrentClient`] before starting its read loop.
pub struct ConcurrentClientBuilder<S> {
    stream: S,
    codec: Codec,
    request_timeout: Duration,
}

impl<S> ConcurrentClientBuilder<S>
where
    S: Stream + Unpin + Send + 'static,
{
    /// Sets the per-request timeout applied to calls on this client.
    pub fn with_timeout(mut self, request_timeout: Duration) -> Self {
        self.request_timeout = request_timeout;
        self
    }

    /// Sets the maximum wire-frame payload size, in bytes, accepted and emitted by this client.
    pub fn with_max_frame_len(mut self, max_frame_len: usize) -> Self {
        self.codec = self.codec.with_max_frame_len(max_frame_len);
        self
    }

    /// Selects length-prefixed MessagePack framing while preserving the frame limit.
    #[cfg(feature = "msgpack")]
    pub fn with_msgpack(mut self) -> Self {
        self.codec = self.codec.with_msgpack();
        self
    }

    /// Builds the configured concurrent client and starts its response dispatcher.
    pub fn build(self) -> ConcurrentClient<S> {
        ConcurrentClient::with_codec(self.stream, self.codec, self.request_timeout)
    }
}

/// A concurrent client for an owned stream.
///
/// Unlike [`Client`], this type dispatches responses in a background task, so
/// generated clients can share one connection without an outer request mutex.
pub struct ConcurrentClient<S> {
    dispatcher: RequestDispatcher<CodecWriter<S>>,
    _stream: PhantomData<fn() -> S>,
}

impl<S> ConcurrentClient<S>
where
    S: Stream + Unpin + Send + 'static,
{
    /// Creates a builder for configuring timeout, framing, and frame limits.
    pub fn builder(stream: S) -> ConcurrentClientBuilder<S> {
        ConcurrentClientBuilder {
            stream,
            codec: Codec::json(),
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
        }
    }

    /// Creates a concurrent JSON client with the default 30-second request timeout.
    pub fn new(stream: S) -> Self {
        Self::builder(stream).build()
    }

    /// Creates a concurrent JSON client with a custom per-request timeout.
    pub fn with_timeout(stream: S, request_timeout: Duration) -> Self {
        Self::builder(stream).with_timeout(request_timeout).build()
    }

    /// Creates a concurrent JSON client with a custom maximum wire-frame payload length.
    pub fn with_max_frame_len(stream: S, max_frame_len: usize) -> Self {
        Self::builder(stream)
            .with_max_frame_len(max_frame_len)
            .build()
    }

    /// Creates a concurrent MessagePack client with the default 30-second request timeout.
    #[cfg(feature = "msgpack")]
    pub fn new_msgpack(stream: S) -> Self {
        Self::builder(stream).with_msgpack().build()
    }

    /// Creates a concurrent MessagePack client with a custom per-request timeout.
    #[cfg(feature = "msgpack")]
    pub fn with_timeout_msgpack(stream: S, request_timeout: Duration) -> Self {
        Self::builder(stream)
            .with_msgpack()
            .with_timeout(request_timeout)
            .build()
    }

    fn with_codec(stream: S, codec: Codec, request_timeout: Duration) -> Self {
        let (read_half, write_half) = tokio::io::split(stream);
        let writer = CodecWriter {
            writer: Mutex::new(Some(BufWriter::new(write_half))),
            codec,
        };
        let reader = CodecReader {
            reader: BufReader::new(read_half),
            codec,
        };
        let config = DispatcherConfig {
            first_request_id: 1,
            request_timeout,
            write_error_message: "rpc client write failed",
        };
        Self {
            dispatcher: RequestDispatcher::new(writer, reader, config, None),
            _stream: PhantomData,
        }
    }

    /// Sends a request and awaits its matching response.
    pub async fn call<P, T>(&self, method: &str, params: P) -> Result<T, Error>
    where
        P: Serialize,
        T: DeserializeOwned,
    {
        self.dispatcher.call(method, params).await
    }

    /// Sends a request and awaits its matching response under a per-call timeout.
    pub async fn call_with_timeout<P, T>(
        &self,
        method: &str,
        params: P,
        timeout: Duration,
    ) -> Result<T, Error>
    where
        P: Serialize,
        T: DeserializeOwned,
    {
        self.dispatcher
            .call_with_timeout(method, params, timeout)
            .await
    }

    /// Sends a fire-and-forget notification.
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

    /// Closes the client, failing pending calls and shutting down the transport writer.
    pub async fn close(&self) -> Result<(), Error> {
        self.dispatcher.close().await
    }
}
