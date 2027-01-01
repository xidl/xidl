mod io;
#[cfg(test)]
mod tests;

use std::time::Duration;
use tokio::sync::{Mutex, mpsc};
use tokio::task::{JoinHandle, JoinSet};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::tls_config::{TransportUrl, build_client_config, build_server_acceptor, io_other};
use super::{AcceptError, FrameKind, Listener, PeerInfo, Stream, TransportOptions};

pub use io::WebSocketIo;

type DynStream = Box<dyn Stream + Unpin + Send + 'static>;
type AcceptItem = std::io::Result<(DynStream, PeerInfo)>;

const ACCEPT_CHANNEL_CAPACITY: usize = 128;
const MAX_CONCURRENT_HANDSHAKES: usize = 128;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Small headroom over max frame length for framing delimiters or 4-byte length prefixes.
const WEBSOCKET_FRAME_HEADROOM: usize = 16;

#[derive(Clone)]
enum ServerTls {
    Disabled,
    Enabled(tokio_rustls::TlsAcceptor),
}

struct AcceptLoopConfig {
    tls: ServerTls,
    options: TransportOptions,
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
        Self::bind_with_options(
            endpoint,
            TransportOptions::new().with_frame_kind(frame_kind),
        )
        .await
    }

    pub(crate) async fn bind_with_options(
        endpoint: &str,
        options: TransportOptions,
    ) -> std::io::Result<Self> {
        let url = TransportUrl::parse(endpoint, &["ws", "wss"])?;
        let tls = if url.scheme() == "wss" {
            let cert = url.required_param("cert", "XIDL_WSS_CERT")?;
            let key = url.required_param("key", "XIDL_WSS_KEY")?;
            ServerTls::Enabled(build_server_acceptor(&cert, &key).await?)
        } else {
            ServerTls::Disabled
        };
        let listener = tokio::net::TcpListener::bind(url.bind_addr()?).await?;
        let resolved_endpoint = url.resolved_endpoint(listener.local_addr()?);
        let (tx, rx) = mpsc::channel(ACCEPT_CHANNEL_CAPACITY);
        let config = AcceptLoopConfig { tls, options };
        let accept_task = tokio::spawn(Self::run_accept_loop(listener, config, tx));
        Ok(Self {
            endpoint: resolved_endpoint,
            rx: Mutex::new(rx),
            accept_task,
        })
    }

    pub(super) fn websocket_config(max_frame_len: usize) -> WebSocketConfig {
        let limit = max_frame_len.saturating_add(WEBSOCKET_FRAME_HEADROOM);
        WebSocketConfig::default()
            .max_message_size(Some(limit))
            .max_frame_size(Some(limit))
    }

    async fn run_accept_loop(
        listener: tokio::net::TcpListener,
        config: AcceptLoopConfig,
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
                            let tls = config.tls.clone();
                            let options = config.options;
                            handshakes.spawn(async move {
                                if let Ok(Some(stream)) = tokio::time::timeout(
                                    HANDSHAKE_TIMEOUT,
                                    Self::upgrade_connection(tcp, tls, options),
                                )
                                .await
                                {
                                    let _ = tx.send(Ok((stream, PeerInfo::Tcp(peer)))).await;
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

    async fn upgrade_connection(
        tcp: tokio::net::TcpStream,
        tls: ServerTls,
        options: TransportOptions,
    ) -> Option<DynStream> {
        let config = Some(Self::websocket_config(options.max_frame_len()));
        let frame_kind = options.frame_kind();
        match tls {
            ServerTls::Disabled => {
                let ws = tokio_tungstenite::accept_async_with_config(tcp, config)
                    .await
                    .ok()?;
                Some(Box::new(WebSocketIo::with_frame_kind(ws, frame_kind)))
            }
            ServerTls::Enabled(acceptor) => {
                let tls = acceptor.accept(tcp).await.ok()?;
                let ws = tokio_tungstenite::accept_async_with_config(tls, config)
                    .await
                    .ok()?;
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
    async fn accept(&self) -> std::io::Result<(DynStream, PeerInfo)> {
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
        options: TransportOptions,
    ) -> std::io::Result<DynStream> {
        let endpoint = TransportUrl::parse(endpoint, &["ws", "wss"])?;
        let connector = if endpoint.scheme() == "wss" {
            let _ = endpoint.host_port()?;
            if let Some(ca) = endpoint.optional_param_or_env("ca", "XIDL_WSS_CA") {
                let config = build_client_config(&ca).await?;
                Some(tokio_tungstenite::Connector::Rustls(config))
            } else {
                None
            }
        } else {
            None
        };
        let sanitized_url = endpoint.sanitized_ws_url();
        let (ws, _) = tokio_tungstenite::connect_async_tls_with_config(
            sanitized_url,
            Some(WebSocketListener::websocket_config(options.max_frame_len())),
            false,
            connector,
        )
        .await
        .map_err(io_other)?;
        Ok(Box::new(WebSocketIo::with_frame_kind(
            ws,
            options.frame_kind(),
        )))
    }
}

/// Connects to a WebSocket endpoint using UTF-8 text framing.
pub async fn connect_websocket(endpoint: &str) -> std::io::Result<DynStream> {
    WebSocketConnector::connect(endpoint, TransportOptions::new()).await
}
