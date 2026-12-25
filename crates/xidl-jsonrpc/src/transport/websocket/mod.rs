mod io;
#[cfg(test)]
mod tests;

use std::net::SocketAddr;
use tokio::sync::{Mutex, mpsc};
use tokio::task::{JoinHandle, JoinSet};

use super::tls_config::{TransportUrl, build_client_config, build_server_acceptor, io_other};
use super::{AcceptError, FrameKind, Listener, Stream};

pub use io::WebSocketIo;

type DynStream = Box<dyn Stream + Unpin + Send + 'static>;
type AcceptItem = std::io::Result<(DynStream, SocketAddr)>;

const ACCEPT_CHANNEL_CAPACITY: usize = 128;

#[derive(Clone)]
enum ServerTls {
    Disabled,
    Enabled(tokio_rustls::TlsAcceptor),
}

struct AcceptLoopConfig {
    tls: ServerTls,
    frame_kind: FrameKind,
}

/// WebSocket transport listener backed by a background accept loop.
pub struct WebSocketListener {
    endpoint: String,
    rx: Mutex<mpsc::Receiver<AcceptItem>>,
    accept_task: JoinHandle<()>,
}

impl WebSocketListener {
    /// Binds a WebSocket listener to `endpoint` using UTF-8 text framing.
    pub async fn bind(endpoint: &str) -> std::io::Result<Self> {
        Self::bind_with_frame_kind(endpoint, FrameKind::Text).await
    }

    /// Binds a WebSocket listener to `endpoint` with explicit payload framing.
    pub async fn bind_with_frame_kind(
        endpoint: &str,
        frame_kind: FrameKind,
    ) -> std::io::Result<Self> {
        let url = TransportUrl::parse(endpoint, &["ws", "wss"])?;
        let tls = if url.scheme() == "wss" {
            let cert = url.required_param("cert", "XIDL_WSS_CERT")?;
            let key = url.required_param("key", "XIDL_WSS_KEY")?;
            ServerTls::Enabled(build_server_acceptor(&cert, &key)?)
        } else {
            ServerTls::Disabled
        };
        let listener = tokio::net::TcpListener::bind(url.bind_addr()?).await?;
        let resolved_endpoint = url.resolved_endpoint(listener.local_addr()?);
        let (tx, rx) = mpsc::channel(ACCEPT_CHANNEL_CAPACITY);
        let config = AcceptLoopConfig { tls, frame_kind };
        let accept_task = tokio::spawn(Self::run_accept_loop(listener, config, tx));
        Ok(Self {
            endpoint: resolved_endpoint,
            rx: Mutex::new(rx),
            accept_task,
        })
    }

    async fn run_accept_loop(
        listener: tokio::net::TcpListener,
        config: AcceptLoopConfig,
        tx: mpsc::Sender<AcceptItem>,
    ) {
        let mut handshakes = JoinSet::new();
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    match accepted {
                        Ok((tcp, peer)) => {
                            let tx = tx.clone();
                            let tls = config.tls.clone();
                            let frame_kind = config.frame_kind;
                            handshakes.spawn(async move {
                                if let Some(stream) =
                                    Self::upgrade_connection(tcp, tls, frame_kind).await
                                {
                                    let _ = tx.send(Ok((stream, peer))).await;
                                }
                            });
                        }
                        Err(err) if AcceptError::is_transient(&err) => continue,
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

    async fn upgrade_connection(
        tcp: tokio::net::TcpStream,
        tls: ServerTls,
        frame_kind: FrameKind,
    ) -> Option<DynStream> {
        match tls {
            ServerTls::Disabled => {
                let ws = tokio_tungstenite::accept_async(tcp).await.ok()?;
                Some(Box::new(WebSocketIo::with_frame_kind(ws, frame_kind)))
            }
            ServerTls::Enabled(acceptor) => {
                let tls = acceptor.accept(tcp).await.ok()?;
                let ws = tokio_tungstenite::accept_async(tls).await.ok()?;
                Some(Box::new(WebSocketIo::with_frame_kind(ws, frame_kind)))
            }
        }
    }
}

impl Drop for WebSocketListener {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

#[async_trait::async_trait]
impl Listener for WebSocketListener {
    async fn accept(&self) -> std::io::Result<(DynStream, SocketAddr)> {
        let mut rx = self.rx.lock().await;
        rx.recv().await.unwrap_or_else(|| {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "websocket listener closed",
            ))
        })
    }

    fn endpoint(&self) -> Option<String> {
        Some(self.endpoint.clone())
    }
}

pub(crate) struct WebSocketConnector;

impl WebSocketConnector {
    pub(crate) async fn connect(
        endpoint: &str,
        frame_kind: FrameKind,
    ) -> std::io::Result<DynStream> {
        let endpoint = TransportUrl::parse(endpoint, &["ws", "wss"])?;
        let connector = if endpoint.scheme() == "wss" {
            let ca = endpoint.required_param("ca", "XIDL_WSS_CA")?;
            let _ = endpoint.host_port()?;
            let config = build_client_config(&ca)?;
            Some(tokio_tungstenite::Connector::Rustls(config))
        } else {
            None
        };
        let (ws, _) = tokio_tungstenite::connect_async_tls_with_config(
            endpoint.as_str(),
            None,
            false,
            connector,
        )
        .await
        .map_err(io_other)?;
        Ok(Box::new(WebSocketIo::with_frame_kind(ws, frame_kind)))
    }
}

/// Connects to a WebSocket endpoint using UTF-8 text framing.
pub async fn connect_websocket(endpoint: &str) -> std::io::Result<DynStream> {
    WebSocketConnector::connect(endpoint, FrameKind::Text).await
}
