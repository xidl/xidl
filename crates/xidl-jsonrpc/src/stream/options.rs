use super::{
    ClientStreamWriter, Reader, ReaderWriter, open_bidi_client_with, open_bidi_server_with,
    open_server_stream_client_with,
};
use crate::Error;
use crate::codec::Codec;
use serde_json::Value;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};

/// Framing and timeout options for opening JSON-RPC streaming sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamOptions {
    codec: Codec,
    write_timeout: Option<Duration>,
    handshake_timeout: Option<Duration>,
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
            write_timeout: None,
            handshake_timeout: None,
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

    /// Sets the per-frame write timeout applied by outbound stream writers.
    pub const fn with_write_timeout(mut self, timeout: Duration) -> Self {
        self.write_timeout = Some(timeout);
        self
    }

    /// Sets the deadline for completing the initial stream handshake request and ack.
    pub const fn with_handshake_timeout(mut self, timeout: Duration) -> Self {
        self.handshake_timeout = Some(timeout);
        self
    }

    /// Returns the configured maximum wire-frame payload size, in bytes.
    pub const fn max_frame_len(self) -> usize {
        self.codec.max_frame_len()
    }

    /// Returns the configured per-frame write timeout, when set.
    pub const fn write_timeout(self) -> Option<Duration> {
        self.write_timeout
    }

    /// Returns the configured stream handshake timeout, when set.
    pub const fn handshake_timeout(self) -> Option<Duration> {
        self.handshake_timeout
    }

    pub(super) const fn codec(self) -> Codec {
        self.codec
    }

    /// Opens a server-side bidirectional stream using these options.
    pub fn open_bidi_server<S>(self, io: S) -> ReaderWriter<Value, Value>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        open_bidi_server_with(io, self)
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
        open_bidi_client_with(io, method, self).await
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
        open_server_stream_client_with(io, method, params, self).await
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
        ClientStreamWriter::open_with_options(io, method, self).await
    }
}
