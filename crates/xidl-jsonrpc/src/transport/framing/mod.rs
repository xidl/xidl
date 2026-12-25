#[cfg(test)]
mod test;

#[cfg(feature = "tokio")]
use super::{BoundListener, Stream};

/// Payload representation used by message-oriented transports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameKind {
    /// UTF-8 text frames, used by line-delimited JSON codecs.
    Text,
    /// Opaque binary frames, used by length-prefixed MessagePack codecs.
    Binary,
}

/// Transport options configured before binding a listener or opening a stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransportOptions {
    frame_kind: FrameKind,
}

impl Default for TransportOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl TransportOptions {
    /// Creates transport options with default UTF-8 text framing.
    pub const fn new() -> Self {
        Self {
            frame_kind: FrameKind::Text,
        }
    }

    /// Selects the payload framing mode used by message-oriented transports.
    pub const fn with_frame_kind(mut self, frame_kind: FrameKind) -> Self {
        self.frame_kind = frame_kind;
        self
    }

    /// Returns the configured payload framing mode.
    pub const fn frame_kind(self) -> FrameKind {
        self.frame_kind
    }

    /// Binds a listener for `endpoint` using these transport options.
    #[cfg(feature = "tokio")]
    pub async fn bind(self, endpoint: &str) -> std::io::Result<BoundListener> {
        super::endpoint::Endpoint::parse(endpoint).bind(self).await
    }

    /// Connects to `endpoint` using these transport options.
    #[cfg(feature = "tokio")]
    pub async fn connect(
        self,
        endpoint: &str,
    ) -> std::io::Result<Box<dyn Stream + Unpin + Send + 'static>> {
        super::endpoint::Endpoint::parse(endpoint)
            .connect(self)
            .await
    }

    /// Connects to a WebSocket endpoint using the configured payload framing.
    #[cfg(feature = "transport-websocket")]
    pub async fn connect_websocket(
        self,
        endpoint: &str,
    ) -> std::io::Result<Box<dyn Stream + Unpin + Send + 'static>> {
        super::websocket::WebSocketConnector::connect(endpoint, self.frame_kind).await
    }
}
