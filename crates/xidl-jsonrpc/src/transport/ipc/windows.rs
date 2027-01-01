use std::ffi::c_void;
use std::path::Path;
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use tokio::sync::Mutex;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

use super::pipe_name::WindowsPipeName;
use super::pipe_security::{OwnerOnlySecurityDescriptor, WindowsConnectRetry, WindowsPipeSecurity};
use crate::transport::{Listener, PeerInfo, Stream};

/// Windows named-pipe transport listener.
pub struct IpcListener {
    pipe_name: WindowsPipeName,
    sddl_wide: Vec<u16>,
    server: Mutex<Option<NamedPipeServer>>,
}

impl IpcListener {
    /// Binds a local-only Windows named pipe derived from `path` with an owner-only DACL.
    pub fn bind(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let raw = path.as_ref().to_str().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "ipc pipe path must be valid utf-8",
            )
        })?;
        let pipe_name = WindowsPipeName::parse(raw)?;
        let sddl_wide = WindowsPipeSecurity::current_user_sddl_wide()?;
        let server = Self::create_pipe_instance(&pipe_name, &sddl_wide, true)?;
        Ok(Self {
            pipe_name,
            sddl_wide,
            server: Mutex::new(Some(server)),
        })
    }

    fn create_pipe_instance(
        pipe_name: &WindowsPipeName,
        sddl_wide: &[u16],
        first_instance: bool,
    ) -> std::io::Result<NamedPipeServer> {
        let mut sd = OwnerOnlySecurityDescriptor::from_wide_sddl(sddl_wide)?;
        let mut sa = sd.security_attributes();
        let mut options = ServerOptions::new();
        options.reject_remote_clients(true);
        if first_instance {
            options.first_pipe_instance(true);
        }
        // SAFETY: `sa` points to a valid `SECURITY_ATTRIBUTES` backed by `sd`
        // which stays alive until `create_with_security_attributes_raw` returns.
        unsafe {
            options.create_with_security_attributes_raw(
                pipe_name.as_str(),
                (&mut sa as *mut SECURITY_ATTRIBUTES).cast::<c_void>(),
            )
        }
    }
}

#[async_trait::async_trait]
impl Listener for IpcListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(Box<dyn Stream + Unpin + Send + 'static>, PeerInfo)> {
        let mut guard = self.server.lock().await;
        if guard.is_none() {
            let fresh = Self::create_pipe_instance(&self.pipe_name, &self.sddl_wide, false)?;
            *guard = Some(fresh);
        }
        let Some(server) = guard.as_mut() else {
            return Err(std::io::Error::other(
                "windows ipc listener missing server pipe instance",
            ));
        };
        if let Err(err) = server.connect().await {
            let _ = guard.take();
            return Err(err);
        }
        let connected = guard.take().ok_or_else(|| {
            std::io::Error::other("windows ipc listener missing connected pipe instance")
        })?;
        let pid = WindowsPipeSecurity::client_pid(&connected);
        // Best-effort pre-create the replacement pipe before handoff; if it
        // fails, `self.server` stays `None` (never poisoned with `connected`)
        // and the next `accept()` recreates a fresh instance.
        if let Ok(next) = Self::create_pipe_instance(&self.pipe_name, &self.sddl_wide, false) {
            *guard = Some(next);
        }
        Ok((Box::new(connected), PeerInfo::WindowsPipe { pid }))
    }

    fn endpoint(&self) -> Option<String> {
        Some(self.pipe_name.endpoint())
    }
}

struct WindowsIpcConnector;

impl WindowsIpcConnector {
    async fn connect(path: &str) -> std::io::Result<Box<dyn Stream + Unpin + Send + 'static>> {
        let pipe_name = WindowsPipeName::parse(path)?;
        let mut retry = WindowsConnectRetry::new();
        loop {
            match ClientOptions::new().open(pipe_name.as_str()) {
                Ok(client) => return Ok(Box::new(client)),
                Err(err) if retry.should_retry(err.raw_os_error()) => {
                    tokio::time::sleep(WindowsConnectRetry::RETRY_DELAY).await;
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
