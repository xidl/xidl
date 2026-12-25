use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::Path;
use std::sync::{Arc, LazyLock};

use dashmap::DashMap;
use s2n_quic::client::Connect;
use tokio::sync::{Mutex, mpsc};
use tokio::task::{JoinHandle, JoinSet};

use super::tls_config::{TransportUrl, io_other};
use super::{Listener, Stream, loopback_peer_addr};

type DynStream = Box<dyn Stream + Unpin + Send + 'static>;

const ACCEPT_CHANNEL_CAPACITY: usize = 128;
const DEFAULT_CERT: &str = "cert.pem";
const DEFAULT_KEY: &str = "key.pem";
const DEFAULT_CA: &str = "cert.pem";
const DEFAULT_SERVER_NAME: &str = "localhost";

struct QuicConfig {
    endpoint: TransportUrl,
}

impl QuicConfig {
    fn parse(endpoint: &str) -> std::io::Result<Self> {
        Ok(Self {
            endpoint: TransportUrl::parse(endpoint, &["quic"])?,
        })
    }

    fn addr(&self) -> std::io::Result<String> {
        let (host, port) = self.endpoint.host_port()?;
        Ok(format!("{host}:{port}"))
    }

    fn resolved_endpoint(&self, local_addr: SocketAddr) -> String {
        self.endpoint.resolved_endpoint(local_addr)
    }

    fn cert_path(&self) -> String {
        self.endpoint
            .param_or_env_or("cert", "XIDL_QUIC_CERT", DEFAULT_CERT)
    }

    fn key_path(&self) -> String {
        self.endpoint
            .param_or_env_or("key", "XIDL_QUIC_KEY", DEFAULT_KEY)
    }

    fn ca_path(&self) -> String {
        self.endpoint
            .param_or_env_or("ca", "XIDL_QUIC_CA", DEFAULT_CA)
    }

    fn server_name(&self) -> String {
        self.endpoint
            .param_or_env_or("server_name", "XIDL_QUIC_SERVER_NAME", DEFAULT_SERVER_NAME)
    }
}

/// QUIC transport listener backed by a background accept loop.
pub struct QuicListener {
    endpoint: String,
    rx: Mutex<mpsc::Receiver<(DynStream, SocketAddr)>>,
    accept_task: JoinHandle<()>,
}

impl QuicListener {
    /// Binds a QUIC listener to `endpoint`.
    pub fn bind(endpoint: &str) -> std::io::Result<Self> {
        let cfg = QuicConfig::parse(endpoint)?;
        let cert = cfg.cert_path();
        let key = cfg.key_path();
        let addr = cfg.addr()?;
        let server = s2n_quic::Server::builder()
            .with_tls((Path::new(&cert), Path::new(&key)))
            .map_err(io_other)?
            .with_io(addr.as_str())
            .map_err(io_other)?
            .start()
            .map_err(io_other)?;
        let local_addr = server.local_addr()?;
        let resolved_endpoint = cfg.resolved_endpoint(local_addr);

        let (tx, rx) = mpsc::channel(ACCEPT_CHANNEL_CAPACITY);
        let accept_task = tokio::spawn(Self::run_accept_loop(server, tx));
        Ok(Self {
            endpoint: resolved_endpoint,
            rx: Mutex::new(rx),
            accept_task,
        })
    }

    async fn run_accept_loop(
        mut server: s2n_quic::Server,
        tx: mpsc::Sender<(DynStream, SocketAddr)>,
    ) {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                accepted = server.accept() => {
                    let Some(mut connection) = accepted else {
                        break;
                    };
                    let tx = tx.clone();
                    connections.spawn(async move {
                        let peer = connection
                            .remote_addr()
                            .unwrap_or_else(|_| loopback_peer_addr());
                        while let Ok(Some(stream)) = connection.accept_bidirectional_stream().await {
                            if tx.send((Box::new(stream) as DynStream, peer)).await.is_err() {
                                break;
                            }
                        }
                    });
                }
                Some(_) = connections.join_next(), if !connections.is_empty() => {}
                _ = tx.closed() => break,
            }
        }
    }
}

impl Drop for QuicListener {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

#[async_trait::async_trait]
impl Listener for QuicListener {
    async fn accept(&self) -> std::io::Result<(DynStream, SocketAddr)> {
        let mut rx = self.rx.lock().await;
        rx.recv().await.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "quic listener closed")
        })
    }

    fn endpoint(&self) -> Option<String> {
        Some(self.endpoint.clone())
    }
}

struct QuicClientConnection {
    _client: s2n_quic::Client,
    connection: Mutex<s2n_quic::connection::Connection>,
}

type ConnectionCache = DashMap<String, Arc<QuicClientConnection>>;
static CONNECTIONS: LazyLock<ConnectionCache> = LazyLock::new(DashMap::new);

/// Per-endpoint locks that serialize first-time QUIC connects.
///
/// Without this, concurrent `connect_quic` calls for an uncached endpoint
/// would each establish a separate QUIC connection.
static CONNECT_LOCKS: LazyLock<DashMap<String, Arc<Mutex<()>>>> = LazyLock::new(DashMap::new);

/// Connects to a QUIC endpoint, reusing a cached connection when possible.
pub async fn connect_quic(endpoint: &str) -> std::io::Result<DynStream> {
    let key = endpoint.to_string();

    // Fast path: reuse an established QUIC connection when it can still open
    // streams. A dead connection is evicted so a later call reconnects.
    let cached_connection = CONNECTIONS.get(&key).map(|entry| Arc::clone(entry.value()));
    if let Some(cached) = cached_connection {
        let opened = {
            let mut connection = cached.connection.lock().await;
            connection.open_bidirectional_stream().await
        };
        if let Ok(stream) = opened {
            return Ok(Box::new(stream));
        }
        CONNECTIONS.remove_if(&key, |_, existing| Arc::ptr_eq(existing, &cached));
    }

    // Serialize concurrent first-time connects to the same endpoint.
    let endpoint_lock = CONNECT_LOCKS
        .entry(key.clone())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone();
    let _guard = endpoint_lock.lock().await;

    // Another task may have established the connection while we waited.
    let cached_connection = CONNECTIONS.get(&key).map(|entry| Arc::clone(entry.value()));
    if let Some(connection) = cached_connection {
        let mut connection = connection.connection.lock().await;
        let stream = connection
            .open_bidirectional_stream()
            .await
            .map_err(io_other)?;
        return Ok(Box::new(stream));
    }

    let cfg = QuicConfig::parse(endpoint)?;
    let ca = cfg.ca_path();
    let client = s2n_quic::Client::builder()
        .with_tls(Path::new(&ca))
        .map_err(io_other)?
        .with_io(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .map_err(io_other)?
        .start()
        .map_err(io_other)?;
    let connect = Connect::new(cfg.addr()?.parse::<SocketAddr>().map_err(io_other)?)
        .with_server_name(cfg.server_name());
    let mut connection = client.connect(connect).await.map_err(io_other)?;
    let stream = connection
        .open_bidirectional_stream()
        .await
        .map_err(io_other)?;
    let shared = Arc::new(QuicClientConnection {
        _client: client,
        connection: Mutex::new(connection),
    });
    CONNECTIONS.insert(key, shared);
    Ok(Box::new(stream))
}

#[cfg(test)]
mod tests;
