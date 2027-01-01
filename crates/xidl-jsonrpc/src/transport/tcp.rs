use super::{Listener, PeerInfo, Stream};

/// TCP transport listener.
pub struct TcpListener {
    inner: tokio::net::TcpListener,
}

impl TcpListener {
    /// Binds a TCP listener to `addr`.
    pub async fn bind(addr: &str) -> std::io::Result<Self> {
        let inner = tokio::net::TcpListener::bind(addr).await?;
        Ok(Self { inner })
    }
}

#[async_trait::async_trait]
impl Listener for TcpListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(Box<dyn Stream + Unpin + Send + 'static>, PeerInfo)> {
        let (stream, peer) = self.inner.accept().await?;
        let _ = stream.set_nodelay(true);
        Ok((Box::new(stream), PeerInfo::Tcp(peer)))
    }

    fn endpoint(&self) -> Option<String> {
        self.inner
            .local_addr()
            .ok()
            .map(|addr| format!("tcp://{addr}"))
    }
}
