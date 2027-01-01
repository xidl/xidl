#[cfg(feature = "tokio")]
mod core;
#[cfg(feature = "tokio")]
mod endpoint;
mod framing;
#[cfg(feature = "tokio")]
mod inproc;
#[cfg(feature = "tokio")]
mod io;
#[cfg(all(feature = "transport-ipc", any(unix, windows)))]
mod ipc;
#[cfg(feature = "transport-quic")]
mod quic;
#[cfg(feature = "transport-tcp")]
mod tcp;
#[cfg(feature = "transport-tls")]
mod tls;
#[cfg(any(
    feature = "transport-tls",
    feature = "transport-websocket",
    feature = "transport-quic"
))]
mod tls_config;
#[cfg(feature = "transport-websocket")]
mod websocket;

#[cfg(all(
    test,
    any(
        feature = "transport-tls",
        feature = "transport-websocket",
        feature = "transport-quic"
    )
))]
mod test_certs;
#[cfg(all(test, feature = "transport-ipc", unix))]
pub(crate) mod test_ipc;
#[cfg(all(test, feature = "tokio"))]
mod tests;

#[cfg(feature = "tokio")]
pub(crate) use core::AcceptError;
#[cfg(feature = "tokio")]
pub(crate) use core::loopback_peer_addr;
#[cfg(all(
    feature = "tokio",
    any(
        not(any(unix, windows)),
        not(feature = "transport-ipc"),
        not(feature = "transport-tcp"),
        not(feature = "transport-quic"),
        not(feature = "transport-tls"),
        not(feature = "transport-websocket")
    )
))]
pub(crate) use core::unsupported;
#[cfg(feature = "tokio")]
pub use core::{BoundListener, Listener, Stream};
#[cfg(feature = "tokio")]
pub(crate) use framing::DEFAULT_MAX_FRAME_LEN;
pub use framing::{FrameKind, TransportOptions};
#[cfg(feature = "tokio")]
pub use inproc::{InprocListener, connect_inproc};
#[cfg(feature = "tokio")]
pub use io::IoListener;
#[cfg(all(feature = "transport-ipc", any(unix, windows)))]
pub use ipc::{IpcListener, connect_ipc};
#[cfg(feature = "transport-quic")]
pub use quic::{QuicListener, connect_quic};
#[cfg(feature = "transport-tcp")]
pub use tcp::TcpListener;
#[cfg(feature = "transport-tls")]
pub use tls::{TlsListener, connect_tls};
#[cfg(feature = "transport-websocket")]
pub use websocket::{WebSocketIo, WebSocketListener, connect_websocket};

/// Binds a listener for `endpoint` and returns it with the resolved address.
#[cfg(feature = "tokio")]
pub async fn bind(endpoint: &str) -> std::io::Result<BoundListener> {
    TransportOptions::new().bind(endpoint).await
}

/// Connects to `endpoint` and returns its transport stream.
#[cfg(feature = "tokio")]
pub async fn connect(endpoint: &str) -> std::io::Result<Box<dyn Stream + Unpin + Send + 'static>> {
    TransportOptions::new().connect(endpoint).await
}
