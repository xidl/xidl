use std::fs::{DirBuilder, Permissions};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::transport::{Listener, PeerInfo, Stream};

const SOCKET_DIR_MODE: u32 = 0o700;
const SOCKET_FILE_MODE: u32 = 0o600;

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const SUN_PATH_LIMIT: usize = 104;
#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
const SUN_PATH_LIMIT: usize = 108;

/// Unix-domain socket transport listener.
pub struct IpcListener {
    path: PathBuf,
    socket_identity: (u64, u64),
    inner: tokio::net::UnixListener,
    expected_uid: u32,
}

impl IpcListener {
    /// Binds a Unix-domain socket at `path` with owner-only permissions.
    ///
    /// Reclaims a stale socket file only when no live listener answers.
    pub fn bind(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        Self::validate_path(&path)?;
        Self::create_parent_dir(&path)?;
        let inner = match tokio::net::UnixListener::bind(&path) {
            Ok(inner) => inner,
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                Self::reclaim_stale_socket(&path)?;
                tokio::net::UnixListener::bind(&path)?
            }
            Err(err) => return Err(err),
        };
        let metadata = std::fs::symlink_metadata(&path)?;
        if !metadata.file_type().is_socket() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("unix ipc bound path is not a socket: {}", path.display()),
            ));
        }
        let listener = Self {
            path,
            socket_identity: (metadata.dev(), metadata.ino()),
            inner,
            expected_uid: Self::current_euid(),
        };
        std::fs::set_permissions(&listener.path, Permissions::from_mode(SOCKET_FILE_MODE))?;
        Ok(listener)
    }

    #[cfg(test)]
    pub(super) fn with_expected_uid(mut self, expected_uid: u32) -> Self {
        self.expected_uid = expected_uid;
        self
    }

    pub(super) fn current_euid() -> u32 {
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: POSIX `geteuid` takes no arguments, has no preconditions,
        // is thread-safe, and cannot fail.
        unsafe { geteuid() }
    }

    pub(super) fn validate_path(path: &Path) -> std::io::Result<()> {
        let bytes = path.as_os_str().as_bytes();
        if bytes.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "unix ipc socket path must not be empty",
            ));
        }
        if bytes.contains(&0) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "unix ipc socket path must not contain nul bytes",
            ));
        }
        if bytes.len() >= SUN_PATH_LIMIT {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "unix ipc socket path exceeds sun_path limit of {SUN_PATH_LIMIT} bytes (got {} bytes): {}",
                    bytes.len(),
                    path.display()
                ),
            ));
        }
        Ok(())
    }

    fn create_parent_dir(path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            DirBuilder::new()
                .recursive(true)
                .mode(SOCKET_DIR_MODE)
                .create(parent)?;
        }
        Ok(())
    }

    /// Removes a stale socket file at `path` when no live listener answers.
    ///
    /// Verifies the existing path is actually a unix socket owned by the
    /// current effective UID (never unlinking regular files, symlinks, or
    /// sockets owned by another user) and only removes it when a probe
    /// connection is explicitly refused.
    fn reclaim_stale_socket(path: &Path) -> std::io::Result<()> {
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err),
        };
        if !metadata.file_type().is_socket() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                format!(
                    "ipc endpoint exists and is not a socket: {}",
                    path.display()
                ),
            ));
        }
        if metadata.uid() != Self::current_euid() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!(
                    "ipc endpoint is owned by a different uid: {}",
                    path.display()
                ),
            ));
        }
        match std::os::unix::net::UnixStream::connect(path) {
            Ok(_) => Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                format!("ipc endpoint already in use: {}", path.display()),
            )),
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) =>
            {
                match std::fs::remove_file(path) {
                    Ok(()) => Ok(()),
                    Err(remove_err) if remove_err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(remove_err) => Err(remove_err),
                }
            }
            Err(err) => Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                format!(
                    "ipc endpoint cannot be reclaimed ({}): {err}",
                    path.display()
                ),
            )),
        }
    }
}

impl Drop for IpcListener {
    fn drop(&mut self) {
        let Ok(metadata) = std::fs::symlink_metadata(&self.path) else {
            return;
        };
        if (metadata.dev(), metadata.ino()) != self.socket_identity {
            return;
        }
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {}
        }
    }
}

#[async_trait::async_trait]
impl Listener for IpcListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(Box<dyn Stream + Unpin + Send + 'static>, PeerInfo)> {
        loop {
            let (stream, _peer) = self.inner.accept().await?;
            let Ok(cred) = stream.peer_cred() else {
                drop(stream);
                continue;
            };
            if cred.uid() != self.expected_uid {
                drop(stream);
                continue;
            }
            let peer = PeerInfo::Unix {
                uid: cred.uid(),
                gid: cred.gid(),
                pid: cred.pid(),
            };
            return Ok((Box::new(stream), peer));
        }
    }

    fn endpoint(&self) -> Option<String> {
        Some(format!("ipc://{}", self.path.display()))
    }
}

/// Connects to the Unix-domain socket at `path`.
pub async fn connect_ipc(path: &str) -> std::io::Result<Box<dyn Stream + Unpin + Send + 'static>> {
    IpcListener::validate_path(Path::new(path))?;
    let stream = tokio::net::UnixStream::connect(path).await?;
    Ok(Box::new(stream))
}
