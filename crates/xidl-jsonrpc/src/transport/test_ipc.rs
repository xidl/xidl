//! Test-only RAII guard for unique Unix-domain socket paths.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_IPC_ID: AtomicU64 = AtomicU64::new(0);

/// Allocates a unique IPC socket path in `std::env::temp_dir()` and removes
/// any leftover file or directory when dropped.
pub(crate) struct TempIpcPath {
    path: PathBuf,
}

impl TempIpcPath {
    pub(crate) fn new(label: &str) -> Self {
        let id = NEXT_IPC_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("xj-{label}-{}-{id}.sock", std::process::id()));
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn endpoint(&self) -> String {
        format!("ipc://{}", self.path.display())
    }
}

impl Drop for TempIpcPath {
    fn drop(&mut self) {
        if std::fs::remove_file(&self.path).is_err() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}
