use super::PluginCache;
use super::checksum::Checksum;
use super::source::{PluginArchive, PluginDownload};
use crate::library::command::{CommandRunner, argument};
use crate::library::error::LibraryError;
use crate::library::manifest::PluginRepo;
use crate::library::toolchain::target_triple;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// One remote plugin release the cache should materialize.
pub(super) struct Download<'a> {
    pub(super) plugin: &'a str,
    pub(super) repo: &'a PluginRepo,
    pub(super) tag: &'a str,
    pub(super) bin: &'a str,
    pub(super) expected_checksum: Option<&'a str>,
}

/// Extracts a verified plugin archive into the cache.
pub(super) struct PluginInstaller<'a> {
    cache: &'a PluginCache,
}

impl<'a> PluginInstaller<'a> {
    /// Installer that reads archives through `cache`.
    pub(super) fn new(cache: &'a PluginCache) -> Self {
        Self { cache }
    }

    /// Downloads, verifies, and installs `request` when it is not cached.
    pub(super) fn download(&self, request: Download<'_>) -> Result<PathBuf, LibraryError> {
        let directory = self.directory(request.repo, request.tag)?;
        let destination = directory.join(PluginCache::executable_name(request.bin));
        if self.is_cached(&destination, request.expected_checksum) {
            return Ok(destination);
        }
        let archive_name = self.archive_name(request.plugin, request.bin)?;
        let asset = self.fetch(&request, &archive_name)?;
        std::fs::create_dir_all(&directory)
            .map_err(|source| LibraryError::io(&directory, source))?;
        let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let staging = Staging::create(directory.join(format!(
            ".staging-{}-{}-{seq}",
            request.bin,
            std::process::id()
        )))?;
        let archive_path = staging.path.join(&archive_name);
        std::fs::write(&archive_path, asset.bytes())
            .map_err(|source| LibraryError::io(&archive_path, source))?;
        let digest = Checksum::verify(
            request.plugin,
            &archive_path,
            asset.checksum(),
            &archive_name,
        )?;
        if let Some(expected) = request.expected_checksum {
            let expected_lower = expected.to_ascii_lowercase();
            if digest != expected_lower {
                return Err(LibraryError::plugin(
                    request.plugin,
                    format!(
                        "lockfile checksum mismatch for `{archive_name}`: \
                         expected {expected_lower}, got {digest}"
                    ),
                ));
            }
        }
        self.extract(request.plugin, &archive_path, &staging.path)?;
        let binary = self.find_binary(request.plugin, &staging.path, request.bin)?;
        self.place(request.plugin, &binary, &destination)?;
        self.write_checksum_marker(&destination, &digest)?;
        Ok(destination)
    }

    /// Downloads and sidecar-verifies `request`, returning `(target_triple, sha256)`.
    pub(super) fn resolve_checksum(
        &self,
        request: &Download<'_>,
    ) -> Result<(String, String), LibraryError> {
        let triple =
            target_triple().map_err(|err| LibraryError::plugin(request.plugin, err.to_string()))?;
        let archive_name = self.archive_name(request.plugin, request.bin)?;
        let asset = self.fetch(request, &archive_name)?;
        let staging_root = match self.cache.root() {
            Some(root) => {
                std::fs::create_dir_all(root).map_err(|source| LibraryError::io(root, source))?;
                root.to_path_buf()
            }
            None => std::env::temp_dir(),
        };
        let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let staging = Staging::create(staging_root.join(format!(
            ".lock-staging-{}-{}-{seq}",
            request.bin,
            std::process::id()
        )))?;
        let archive_path = staging.path.join(&archive_name);
        std::fs::write(&archive_path, asset.bytes())
            .map_err(|source| LibraryError::io(&archive_path, source))?;
        let digest = Checksum::verify(
            request.plugin,
            &archive_path,
            asset.checksum(),
            &archive_name,
        )?;
        Ok((triple.to_string(), digest))
    }

    /// Reports whether `destination` is installed and satisfies `expected_checksum`.
    fn is_cached(&self, destination: &Path, expected_checksum: Option<&str>) -> bool {
        if !destination.is_file() {
            return false;
        }
        let Some(expected) = expected_checksum else {
            return true;
        };
        let marker = Self::checksum_marker(destination);
        std::fs::read_to_string(marker)
            .is_ok_and(|stored| stored.trim().eq_ignore_ascii_case(expected))
    }

    /// Path to the sibling marker storing the verified archive SHA-256.
    fn checksum_marker(destination: &Path) -> PathBuf {
        let file_name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("plugin");
        destination.with_file_name(format!(".{file_name}.sha256"))
    }

    /// Atomically records the verified archive SHA-256 beside `destination`.
    fn write_checksum_marker(&self, destination: &Path, digest: &str) -> Result<(), LibraryError> {
        let marker = Self::checksum_marker(destination);
        let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary =
            destination.with_file_name(format!(".sha256.{}.{seq}.partial", std::process::id()));
        let cleanup = PartialFile::new(temporary.clone());
        std::fs::write(&temporary, digest)
            .map_err(|source| LibraryError::io(&temporary, source))?;
        #[cfg(windows)]
        if marker.exists() {
            std::fs::remove_file(&marker).map_err(|source| LibraryError::io(&marker, source))?;
        }
        std::fs::rename(&temporary, &marker).map_err(|source| LibraryError::io(&marker, source))?;
        cleanup.commit();
        Ok(())
    }

    /// Cache directory `<root>/<host>/<owner>/<repo>/<tag>`.
    fn directory(&self, repo: &PluginRepo, tag: &str) -> Result<PathBuf, LibraryError> {
        let root = self.cache.root().ok_or(LibraryError::CacheRoot)?;
        Ok(root
            .join(repo.host())
            .join(repo.owner())
            .join(repo.repo())
            .join(tag))
    }

    /// `<bin>-<triple>.tar.gz` on Unix and `<bin>-<triple>.zip` on Windows.
    fn archive_name(&self, plugin: &str, bin: &str) -> Result<String, LibraryError> {
        let triple =
            target_triple().map_err(|err| LibraryError::plugin(plugin, err.to_string()))?;
        let extension = if cfg!(windows) { "zip" } else { "tar.gz" };
        Ok(format!("{bin}-{triple}.{extension}"))
    }

    /// Fetches the archive named by the release convention.
    fn fetch(&self, request: &Download<'_>, archive: &str) -> Result<PluginArchive, LibraryError> {
        let download = PluginDownload::new(
            request.repo.clone(),
            request.tag.to_string(),
            archive.to_string(),
            request.plugin.to_string(),
        );
        self.cache
            .source()
            .fetch(&download)
            .map_err(|err| PluginCache::annotate(request.plugin, err))
    }

    /// Unpacks `archive` into `directory`.
    fn extract(&self, plugin: &str, archive: &Path, directory: &Path) -> Result<(), LibraryError> {
        let flag = if cfg!(windows) { "-xf" } else { "-xzf" };
        CommandRunner::run(
            "tar",
            &[
                flag.to_string(),
                argument(archive),
                "-C".to_string(),
                argument(directory),
            ],
        )
        .map_err(|err| {
            LibraryError::plugin(
                plugin,
                format!("cannot extract `{}`: {err}", archive.display()),
            )
        })
    }

    /// Finds `bin` or `bin.exe` inside the unpacked archive.
    fn find_binary(&self, plugin: &str, root: &Path, bin: &str) -> Result<PathBuf, LibraryError> {
        let names = [bin.to_string(), format!("{bin}.exe")];
        for name in &names {
            let candidate = root.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        self.walk(root, &names)?.ok_or_else(|| {
            LibraryError::plugin(plugin, format!("archive does not contain binary `{bin}`"))
        })
    }

    /// Walks `root` for a file whose name is in `names`.
    fn walk(&self, root: &Path, names: &[String]) -> Result<Option<PathBuf>, LibraryError> {
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let entries =
                std::fs::read_dir(&dir).map_err(|source| LibraryError::io(&dir, source))?;
            for entry in entries {
                let entry = entry.map_err(|source| LibraryError::io(&dir, source))?;
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if path.is_file() && names.iter().any(|wanted| wanted == name) {
                    return Ok(Some(path));
                }
            }
        }
        Ok(None)
    }

    /// Publishes `source` as `destination` only after it is executable.
    ///
    /// The bytes land in a sibling partial file first, so a failed copy cannot
    /// become a cache hit.
    fn place(&self, plugin: &str, source: &Path, destination: &Path) -> Result<(), LibraryError> {
        let file_name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(plugin);
        let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = destination
            .with_file_name(format!(".{file_name}.{}.{seq}.partial", std::process::id()));
        if temporary.exists() {
            std::fs::remove_file(&temporary).map_err(|err| LibraryError::io(&temporary, err))?;
        }
        let cleanup = PartialFile::new(temporary.clone());
        if std::fs::rename(source, &temporary).is_err() {
            std::fs::copy(source, &temporary).map_err(|err| LibraryError::io(&temporary, err))?;
            std::fs::remove_file(source).map_err(|err| LibraryError::io(source, err))?;
        }
        self.make_executable(plugin, &temporary)?;
        #[cfg(windows)]
        if destination.exists() {
            std::fs::remove_file(destination).map_err(|err| LibraryError::io(destination, err))?;
        }
        std::fs::rename(&temporary, destination)
            .map_err(|err| LibraryError::io(destination, err))?;
        cleanup.commit();
        Ok(())
    }

    /// Sets Unix mode `0o755` on the installed binary.
    fn make_executable(&self, plugin: &str, path: &Path) -> Result<(), LibraryError> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata =
                std::fs::metadata(path).map_err(|source| LibraryError::io(path, source))?;
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(path, permissions).map_err(|source| {
                LibraryError::plugin(
                    plugin,
                    format!("cannot mark {} executable: {source}", path.display()),
                )
            })?;
        }
        #[cfg(not(unix))]
        {
            let _ = (plugin, path);
        }
        Ok(())
    }
}

/// Removes a staging directory when installation finishes or fails.
struct Staging {
    path: PathBuf,
}

impl Staging {
    /// Creates an empty staging directory, replacing a leftover from a crash.
    fn create(path: PathBuf) -> Result<Self, LibraryError> {
        if path.exists() {
            std::fs::remove_dir_all(&path).map_err(|source| LibraryError::io(&path, source))?;
        }
        std::fs::create_dir_all(&path).map_err(|source| LibraryError::io(&path, source))?;
        Ok(Self { path })
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Removes a partial installed binary unless [`Self::commit`] disarms it.
struct PartialFile {
    path: Option<PathBuf>,
}

impl PartialFile {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn commit(mut self) {
        self.path = None;
    }
}

impl Drop for PartialFile {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}
