use std::net::SocketAddr;

/// Bidirectional byte stream accepted by transport listeners and clients.
pub trait Stream: tokio::io::AsyncRead + tokio::io::AsyncWrite {}

impl<T> Stream for T where T: tokio::io::AsyncRead + tokio::io::AsyncWrite {}

pub(crate) fn loopback_peer_addr() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 0))
}

#[cfg(any(
    windows,
    not(unix),
    not(feature = "transport-ipc"),
    not(feature = "transport-tcp"),
    not(feature = "transport-quic"),
    not(feature = "transport-tls"),
    not(feature = "transport-websocket")
))]
pub(crate) fn unsupported(message: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Unsupported, message)
}

/// Accepts transport streams and exposes their peer addresses.
#[async_trait::async_trait]
pub trait Listener: Send + Sync {
    /// Waits for the next stream and returns it with its peer address.
    async fn accept(
        &self,
    ) -> std::io::Result<(Box<dyn Stream + Unpin + Send + 'static>, SocketAddr)>;

    /// Returns the resolved endpoint string, when the listener exposes one.
    fn endpoint(&self) -> Option<String> {
        None
    }

    /// Configures the payload kind used by message-oriented listeners.
    fn set_frame_kind(&self, _kind: crate::FrameKind) {}
}

/// A listener paired with the endpoint string it was bound to.
pub struct BoundListener {
    listener: Box<dyn Listener>,
    endpoint: String,
}

impl BoundListener {
    pub(crate) fn new(listener: Box<dyn Listener>, endpoint: String) -> Self {
        Self { listener, endpoint }
    }

    /// Splits the listener from its resolved endpoint string.
    pub fn into_parts(self) -> (Box<dyn Listener>, String) {
        (self.listener, self.endpoint)
    }
}
