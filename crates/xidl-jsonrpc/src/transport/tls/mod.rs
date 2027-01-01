use std::time::Duration;

use tokio::sync::{Mutex, mpsc};
use tokio::task::{JoinHandle, JoinSet};

use super::tls_config::{TransportUrl, build_client_connector, build_server_acceptor, server_name};
use super::{AcceptError, Listener, PeerInfo, Stream};

#[cfg(test)]
mod tests;

type DynStream = Box<dyn Stream + Unpin + Send + 'static>;
type AcceptItem = std::io::Result<(DynStream, PeerInfo)>;

const ACCEPT_CHANNEL_CAPACITY: usize = 128;
const MAX_CONCURRENT_HANDSHAKES: usize = 128;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// TLS transport listener backed by a background accept and handshake loop.
pub struct TlsListener {
    endpoint: String,
    rx: Mutex<mpsc::Receiver<AcceptItem>>,
    accept_task: JoinHandle<()>,
}

impl TlsListener {
    /// Binds a TLS listener to `endpoint`.
    pub async fn bind(endpoint: &str) -> std::io::Result<Self> {
        let url = TransportUrl::parse(endpoint, &["tls"])?;
        let cert = url.required_param("cert", "XIDL_TLS_CERT")?;
        let key = url.required_param("key", "XIDL_TLS_KEY")?;
        let acceptor = build_server_acceptor(&cert, &key).await?;
        let listener = tokio::net::TcpListener::bind(url.bind_addr()?).await?;
        let resolved_endpoint = url.resolved_endpoint(listener.local_addr()?);
        let (tx, rx) = mpsc::channel(ACCEPT_CHANNEL_CAPACITY);
        let accept_task = tokio::spawn(Self::run_accept_loop(listener, acceptor, tx));
        Ok(Self {
            endpoint: resolved_endpoint,
            rx: Mutex::new(rx),
            accept_task,
        })
    }

    async fn run_accept_loop(
        listener: tokio::net::TcpListener,
        acceptor: tokio_rustls::TlsAcceptor,
        tx: mpsc::Sender<AcceptItem>,
    ) {
        let mut handshakes = JoinSet::new();
        loop {
            tokio::select! {
                accepted = listener.accept(), if handshakes.len() < MAX_CONCURRENT_HANDSHAKES => {
                    match accepted {
                        Ok((tcp, peer)) => {
                            let _ = tcp.set_nodelay(true);
                            let tx = tx.clone();
                            let acceptor = acceptor.clone();
                            handshakes.spawn(async move {
                                if let Ok(Ok(tls)) =
                                    tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp))
                                        .await
                                {
                                    let _ = tx
                                        .send(Ok((Box::new(tls) as DynStream, PeerInfo::Tcp(peer))))
                                        .await;
                                }
                            });
                        }
                        Err(err) if AcceptError::is_transient(&err) => continue,
                        Err(err) if AcceptError::is_resource_exhausted(&err) => {
                            tokio::select! {
                                _ = tx.closed() => break,
                                _ = tokio::time::sleep(AcceptError::RESOURCE_EXHAUSTED_BACKOFF) => {
                                    continue;
                                }
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(Err(err)).await;
                            break;
                        }
                    }
                }
                Some(_) = handshakes.join_next(), if !handshakes.is_empty() => {}
                _ = tx.closed() => break,
            }
        }
    }
}

impl Drop for TlsListener {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

#[async_trait::async_trait]
impl Listener for TlsListener {
    async fn accept(&self) -> std::io::Result<(DynStream, PeerInfo)> {
        let mut rx = self.rx.lock().await;
        rx.recv().await.unwrap_or_else(|| {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "tls listener closed",
            ))
        })
    }

    fn endpoint(&self) -> Option<String> {
        Some(self.endpoint.clone())
    }
}

/// Connects to a TLS endpoint.
pub async fn connect_tls(endpoint: &str) -> std::io::Result<DynStream> {
    let endpoint = TransportUrl::parse(endpoint, &["tls"])?;
    let ca = endpoint.required_param("ca", "XIDL_TLS_CA")?;
    let (host, port) = endpoint.host_port()?;
    let server_name = server_name(&host, endpoint.optional_param("server_name"))?;
    let connector = build_client_connector(&ca).await?;
    let tcp = tokio::net::TcpStream::connect(format!("{host}:{port}")).await?;
    let _ = tcp.set_nodelay(true);
    let tls = connector.connect(server_name, tcp).await?;
    Ok(Box::new(tls))
}
