use super::{
    ClientStreamWriter, Reader, ReaderWriter, open_bidi_client_with, open_bidi_server_with,
    open_server_stream_client_with,
};
use crate::Error;
use crate::codec::Codec;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};

/// Framing options for opening JSON-RPC streaming sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamOptions {
    codec: Codec,
}

impl Default for StreamOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamOptions {
    /// Creates stream options using newline-delimited JSON and the default frame limit.
    pub const fn new() -> Self {
        Self {
            codec: Codec::json(),
        }
    }

    /// Selects length-prefixed MessagePack framing while preserving the frame limit.
    #[cfg(feature = "msgpack")]
    pub const fn with_msgpack(mut self) -> Self {
        self.codec = self.codec.with_msgpack();
        self
    }

    /// Sets the maximum wire-frame payload size, in bytes, for opened streams.
    pub const fn with_max_frame_len(mut self, max_frame_len: usize) -> Self {
        self.codec = self.codec.with_max_frame_len(max_frame_len);
        self
    }

    /// Returns the configured maximum wire-frame payload size, in bytes.
    pub const fn max_frame_len(self) -> usize {
        self.codec.max_frame_len()
    }

    /// Opens a server-side bidirectional stream using these options.
    pub fn open_bidi_server<S>(self, io: S) -> ReaderWriter<Value, Value>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        open_bidi_server_with(io, self.codec)
    }

    /// Opens a client-side bidirectional stream using these options.
    pub async fn open_bidi_client<S>(
        self,
        io: S,
        method: &str,
    ) -> Result<ReaderWriter<Value, Value>, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        open_bidi_client_with(io, method, self.codec).await
    }

    /// Opens a client-side server stream using these options.
    pub async fn open_server_stream_client<S>(
        self,
        io: S,
        method: &str,
        params: Value,
    ) -> Result<Reader<'static, Value>, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        open_server_stream_client_with(io, method, params, self.codec).await
    }

    /// Opens a client-streaming call using these options.
    pub async fn open_client_stream<S>(
        self,
        io: S,
        method: &str,
    ) -> Result<ClientStreamWriter<Value, Value>, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        ClientStreamWriter::open_with_codec(io, method, self.codec).await
    }
}
