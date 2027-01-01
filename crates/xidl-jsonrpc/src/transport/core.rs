use std::net::SocketAddr;
use std::time::Duration;

/// Bidirectional byte stream accepted by transport listeners and clients.
pub trait Stream: tokio::io::AsyncRead + tokio::io::AsyncWrite {}

impl<T> Stream for T where T: tokio::io::AsyncRead + tokio::io::AsyncWrite {}

/// Identity metadata describing the remote peer of an accepted transport stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerInfo {
    /// A TCP, TLS, QUIC, or WebSocket peer identified by its socket address.
    Tcp(SocketAddr),
    /// A Unix-domain socket peer identified by kernel peer credentials.
    Unix {
        /// Effective user ID of the connecting process.
        uid: u32,
        /// Effective group ID of the connecting process.
        gid: u32,
        /// Process ID of the connecting process, when reported by the OS.
        pid: Option<i32>,
    },
    /// A Windows named-pipe peer identified by its client process ID.
    WindowsPipe {
        /// Process ID of the connecting client, when reported by Windows.
        pid: Option<u32>,
    },
    /// An in-process transport peer.
    Inproc,
    /// A stream-wrapped or custom transport without structured peer metadata.
    Other,
}

#[cfg(any(
    not(any(unix, windows)),
    not(feature = "transport-ipc"),
    not(feature = "transport-tcp"),
    not(feature = "transport-quic"),
    not(feature = "transport-tls"),
    not(feature = "transport-websocket")
))]
pub(crate) fn unsupported(message: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Unsupported, message)
}

pub(crate) struct AcceptError;

impl AcceptError {
    /// Backoff applied when an accept loop hits temporary file-descriptor exhaustion.
    pub(crate) const RESOURCE_EXHAUSTED_BACKOFF: Duration = Duration::from_millis(50);

    /// Returns whether a listener accept error is scoped to one peer rather than
    /// the listening socket itself.
    pub(crate) fn is_transient(err: &std::io::Error) -> bool {
        matches!(
            err.kind(),
            std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::Interrupted
                | std::io::ErrorKind::NotConnected
        )
    }

    /// Returns whether an accept error indicates temporary file-descriptor exhaustion.
    pub(crate) fn is_resource_exhausted(err: &std::io::Error) -> bool {
        Self::is_fd_exhaustion_code(err.raw_os_error())
    }

    pub(crate) fn is_fd_exhaustion_code(raw_os_error: Option<i32>) -> bool {
        #[cfg(unix)]
        {
            const ENFILE: i32 = 23;
            const EMFILE: i32 = 24;
            matches!(raw_os_error, Some(ENFILE | EMFILE))
        }
        #[cfg(windows)]
        {
            const WSAEMFILE: i32 = 10024;
            matches!(raw_os_error, Some(WSAEMFILE))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = raw_os_error;
            false
        }
    }
}

/// Accepts transport streams and exposes their peer identity.
#[async_trait::async_trait]
pub trait Listener: Send + Sync {
    /// Waits for the next stream and returns it with its peer identity.
    async fn accept(&self)
    -> std::io::Result<(Box<dyn Stream + Unpin + Send + 'static>, PeerInfo)>;

    /// Returns the resolved endpoint string, when the listener exposes one.
    fn endpoint(&self) -> Option<String> {
        None
    }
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
