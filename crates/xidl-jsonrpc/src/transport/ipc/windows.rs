use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use tokio::sync::Mutex;

use super::pipe_name::WindowsPipeName;
use crate::transport::{Listener, Stream, loopback_peer_addr};

const ERROR_PIPE_BUSY: i32 = 231;
const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(5);
const MAX_CONNECT_BUSY_RETRIES: usize = 200;

/// Windows named-pipe transport listener.
pub struct IpcListener {
    pipe_name: WindowsPipeName,
    server: Mutex<NamedPipeServer>,
}

impl IpcListener {
    /// Binds a local-only Windows named pipe derived from `path`.
    pub fn bind(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let raw = path.as_ref().to_str().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "ipc pipe path must be valid utf-8",
            )
        })?;
        let pipe_name = WindowsPipeName::parse(raw)?;
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(pipe_name.as_str())?;
        Ok(Self {
            pipe_name,
            server: Mutex::new(server),
        })
    }
}

#[async_trait::async_trait]
impl Listener for IpcListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(Box<dyn Stream + Unpin + Send + 'static>, SocketAddr)> {
        let mut server = self.server.lock().await;
        server.connect().await?;
        let next = ServerOptions::new()
            .reject_remote_clients(true)
            .create(self.pipe_name.as_str())?;
        let connected = std::mem::replace(&mut *server, next);
        Ok((Box::new(connected), loopback_peer_addr()))
    }

    fn endpoint(&self) -> Option<String> {
        Some(self.pipe_name.endpoint())
    }
}

struct WindowsIpcConnector;

impl WindowsIpcConnector {
    async fn connect(path: &str) -> std::io::Result<Box<dyn Stream + Unpin + Send + 'static>> {
        let pipe_name = WindowsPipeName::parse(path)?;
        let mut retries = 0usize;
        loop {
            match ClientOptions::new().open(pipe_name.as_str()) {
                Ok(client) => return Ok(Box::new(client)),
                Err(err)
                    if err.raw_os_error() == Some(ERROR_PIPE_BUSY)
                        && retries < MAX_CONNECT_BUSY_RETRIES =>
                {
                    retries += 1;
                    tokio::time::sleep(CONNECT_RETRY_DELAY).await;
                }
                Err(err) => return Err(err),
            }
        }
    }
}

/// Connects to the Windows named pipe derived from `path`.
pub async fn connect_ipc(path: &str) -> std::io::Result<Box<dyn Stream + Unpin + Send + 'static>> {
    WindowsIpcConnector::connect(path).await
}
