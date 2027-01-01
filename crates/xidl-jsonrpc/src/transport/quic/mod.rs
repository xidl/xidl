use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, LazyLock};

use dashmap::DashMap;
use s2n_quic::client::Connect;
use tokio::sync::{Mutex, mpsc};
use tokio::task::{JoinHandle, JoinSet};

use super::tls_config::{TransportUrl, io_other, socket_bind_addr};
use super::{Listener, PeerInfo, Stream};

type DynStream = Box<dyn Stream + Unpin + Send + 'static>;

const ACCEPT_CHANNEL_CAPACITY: usize = 128;
const MAX_CONCURRENT_CONNECTIONS: usize = 1024;
const MAX_CACHED_CONNECTIONS: usize = 64;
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
        Ok(socket_bind_addr(&host, port))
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
        let default = self
            .endpoint
            .host_unbracketed()
            .unwrap_or(DEFAULT_SERVER_NAME);
        let raw = self
            .endpoint
            .param_or_env_or("server_name", "XIDL_QUIC_SERVER_NAME", default);
        TransportUrl::strip_ipv6_brackets(&raw).to_string()
    }
}

/// QUIC transport listener backed by a background accept loop.
pub struct QuicListener {
    endpoint: String,
    rx: Mutex<mpsc::Receiver<(DynStream, PeerInfo)>>,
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
        tx: mpsc::Sender<(DynStream, PeerInfo)>,
    ) {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                accepted = server.accept(), if connections.len() < MAX_CONCURRENT_CONNECTIONS => {
                    let Some(mut connection) = accepted else {
                        break;
                    };
                    let tx = tx.clone();
                    connections.spawn(async move {
                        let peer = connection
                            .remote_addr()
                            .map(PeerInfo::Tcp)
                            .unwrap_or(PeerInfo::Other);
                        while let Ok(Some(stream)) = connection.accept_bidirectional_stream().await {
                            if tx.send((Box::new(stream) as DynStream, peer.clone())).await.is_err() {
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
    async fn accept(&self) -> std::io::Result<(DynStream, PeerInfo)> {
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
static CONNECT_LOCKS: LazyLock<DashMap<String, Arc<Mutex<()>>>> = LazyLock::new(DashMap::new);

struct QuicConnectionPool;

impl QuicConnectionPool {
    async fn try_reuse(key: &str) -> Option<DynStream> {
        let cached = CONNECTIONS
            .get(key)
            .map(|entry| Arc::clone(entry.value()))?;
        let opened = {
            let mut connection = cached.connection.lock().await;
            connection.open_bidirectional_stream().await
        };
        if let Ok(stream) = opened {
            return Some(Box::new(stream));
        }
        CONNECTIONS.remove_if(key, |_, existing| Arc::ptr_eq(existing, &cached));
        None
    }

    async fn resolve_peer_addr(addr: &str) -> std::io::Result<SocketAddr> {
        if let Ok(socket_addr) = addr.parse::<SocketAddr>() {
            return Ok(socket_addr);
        }
        tokio::net::lookup_host(addr)
            .await?
            .next()
            .ok_or_else(|| std::io::Error::other(format!("failed to resolve quic address: {addr}")))
    }

    fn insert(key: String, connection: Arc<QuicClientConnection>) {
        if CONNECTIONS.len() >= MAX_CACHED_CONNECTIONS && !CONNECTIONS.contains_key(&key) {
            let evict_key = CONNECTIONS.iter().next().map(|entry| entry.key().clone());
            if let Some(evict_key) = evict_key {
                CONNECTIONS.remove(&evict_key);
            }
        }
        CONNECTIONS.insert(key, connection);
    }

    fn release_lock(key: &str) {
        CONNECT_LOCKS.remove_if(key, |_, lock| Arc::strong_count(lock) == 1);
    }
}

/// Connects to a QUIC endpoint, reusing a cached connection when possible.
pub async fn connect_quic(endpoint: &str) -> std::io::Result<DynStream> {
    let key = endpoint.to_string();

    if let Some(stream) = QuicConnectionPool::try_reuse(&key).await {
        return Ok(stream);
    }

    let endpoint_lock = CONNECT_LOCKS
        .entry(key.clone())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone();
    let result = {
        let _guard = endpoint_lock.lock().await;
        if let Some(stream) = QuicConnectionPool::try_reuse(&key).await {
            Ok(stream)
        } else {
            let cfg = QuicConfig::parse(endpoint)?;
            let peer_addr = QuicConnectionPool::resolve_peer_addr(&cfg.addr()?).await?;
            let bind_addr = match peer_addr {
                SocketAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
                SocketAddr::V6(_) => SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
            };
            let ca = cfg.ca_path();
            let client = s2n_quic::Client::builder()
                .with_tls(Path::new(&ca))
                .map_err(io_other)?
                .with_io(bind_addr)
                .map_err(io_other)?
                .start()
                .map_err(io_other)?;
            let connect = Connect::new(peer_addr).with_server_name(cfg.server_name());
            let mut connection = client.connect(connect).await.map_err(io_other)?;
            let stream = connection
                .open_bidirectional_stream()
                .await
                .map_err(io_other)?;
            let shared = Arc::new(QuicClientConnection {
                _client: client,
                connection: Mutex::new(connection),
            });
            QuicConnectionPool::insert(key.clone(), shared);
            Ok(Box::new(stream) as DynStream)
        }
    };
    drop(endpoint_lock);
    QuicConnectionPool::release_lock(&key);
    result
}

#[cfg(test)]
mod tests;
