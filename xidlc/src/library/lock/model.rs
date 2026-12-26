use crate::library::error::LibraryError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// File name of the manifest lockfile placed beside `xidl.toml`.
pub const LOCK_FILE_NAME: &str = "xidl.lock";

/// Current schema version stored in `xidl.lock`.
pub const LOCK_SCHEMA_VERSION: u32 = 1;

static LOCK_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// One remote Git dependency pinned in `xidl.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedDependency {
    pub(super) name: String,
    pub(super) src: String,
    pub(super) reference: String,
    pub(super) commit: String,
}

impl LockedDependency {
    /// Creates a locked Git dependency entry.
    pub fn new(
        name: impl Into<String>,
        src: impl Into<String>,
        reference: impl Into<String>,
        commit: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            src: src.into(),
            reference: reference.into(),
            commit: commit.into().to_ascii_lowercase(),
        }
    }

    /// Dependency key declared under `[dependencies]`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Declared Git source from `xidl.toml`.
    pub fn src(&self) -> &str {
        &self.src
    }

    /// Declared `tag` or `rev` from `xidl.toml`.
    pub fn reference(&self) -> &str {
        &self.reference
    }

    /// Exact Git commit SHA recorded in `xidl.lock`.
    pub fn commit(&self) -> &str {
        &self.commit
    }

    /// Reports whether `commit` is a full hexadecimal Git commit SHA.
    pub fn is_valid_commit(commit: &str) -> bool {
        (commit.len() == 40 || commit.len() == 64)
            && commit.chars().all(|ch| ch.is_ascii_hexdigit())
    }
}

/// One remote plugin release pinned in `xidl.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedPlugin {
    pub(super) name: String,
    pub(super) repo: String,
    pub(super) bin: String,
    pub(super) tag: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) checksums: BTreeMap<String, String>,
}

impl LockedPlugin {
    /// Creates a locked plugin entry without checksums.
    pub fn new(
        name: impl Into<String>,
        repo: impl Into<String>,
        bin: impl Into<String>,
        tag: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            repo: repo.into(),
            bin: bin.into(),
            tag: tag.into(),
            checksums: BTreeMap::new(),
        }
    }

    /// Replaces the per-platform checksum map on this locked plugin.
    pub fn with_checksums(mut self, checksums: BTreeMap<String, String>) -> Self {
        self.checksums = checksums
            .into_iter()
            .map(|(triple, digest)| (triple, digest.to_ascii_lowercase()))
            .collect();
        self
    }

    /// Records or updates the archive SHA-256 digest for `triple`.
    pub fn insert_checksum(&mut self, triple: impl Into<String>, digest: impl Into<String>) {
        self.checksums
            .insert(triple.into(), digest.into().to_ascii_lowercase());
    }

    /// Plugin key declared under `[plugins]`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Canonical `host/owner/repo` release coordinate.
    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// Executable binary name inside the release archive.
    pub fn bin(&self) -> &str {
        &self.bin
    }

    /// Pinned release tag, such as `v0.3.0`.
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Per-target-triple archive SHA-256 checksums.
    pub fn checksums(&self) -> &BTreeMap<String, String> {
        &self.checksums
    }

    /// Archive SHA-256 digest recorded for `triple`, if present.
    pub fn checksum_for(&self, triple: &str) -> Option<&str> {
        self.checksums.get(triple).map(String::as_str)
    }
}

/// Parsed and validated `xidl.lock` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lockfile {
    pub(super) version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) dependencies: Vec<LockedDependency>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) plugins: Vec<LockedPlugin>,
}

impl Lockfile {
    /// Builds a deterministically sorted lockfile using [`LOCK_SCHEMA_VERSION`].
    pub fn new(mut dependencies: Vec<LockedDependency>, mut plugins: Vec<LockedPlugin>) -> Self {
        dependencies.sort_by(|left, right| left.name.cmp(&right.name));
        plugins.sort_by(|left, right| left.name.cmp(&right.name));
        Self {
            version: LOCK_SCHEMA_VERSION,
            dependencies,
            plugins,
        }
    }

    /// Loads and validates the lockfile stored at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] when the file cannot be read, parsed,
    /// or validated.
    pub fn load(path: &Path) -> Result<Self, LibraryError> {
        let text = std::fs::read_to_string(path).map_err(|source| {
            LibraryError::lockfile(path, format!("cannot read lockfile: {source}"))
        })?;
        Self::parse(path, &text)
    }

    /// Parses and validates lockfile `text`; `path` labels error diagnostics.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] on malformed TOML, unsupported schema
    /// version, duplicate entries, or invalid digests.
    pub fn parse(path: &Path, text: &str) -> Result<Self, LibraryError> {
        let mut parsed: Self = toml::from_str(text).map_err(|err| {
            LibraryError::lockfile(path, format!("cannot parse TOML lockfile: {err}"))
        })?;
        parsed.validate_structure(path)?;
        parsed
            .dependencies
            .sort_by(|left, right| left.name.cmp(&right.name));
        parsed
            .plugins
            .sort_by(|left, right| left.name.cmp(&right.name));
        Ok(parsed)
    }

    /// Renders this lockfile as deterministic pretty-printed TOML.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] when serialization fails.
    pub fn to_toml(&self, path: &Path) -> Result<String, LibraryError> {
        let canonical = Self::new(self.dependencies.clone(), self.plugins.clone());
        toml::to_string_pretty(&canonical).map_err(|err| {
            LibraryError::lockfile(path, format!("cannot serialize TOML lockfile: {err}"))
        })
    }

    /// Atomically writes this lockfile to `path` using a sibling temp file.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] when serialization fails and
    /// [`LibraryError::Io`] when filesystem writes or rename fail.
    pub fn write_atomic(&self, path: &Path) -> Result<(), LibraryError> {
        let content = self.to_toml(path)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| LibraryError::io(parent, source))?;
        }
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(LOCK_FILE_NAME);
        let seq = LOCK_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary =
            path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
        let cleanup = PartialLockfile::new(temporary.clone());
        std::fs::write(&temporary, content)
            .map_err(|source| LibraryError::io(&temporary, source))?;
        #[cfg(windows)]
        if path.exists() {
            std::fs::remove_file(path).map_err(|source| LibraryError::io(path, source))?;
        }
        std::fs::rename(&temporary, path).map_err(|source| LibraryError::io(path, source))?;
        cleanup.commit();
        Ok(())
    }

    /// Schema version recorded in this lockfile.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// Locked remote Git dependencies, sorted by name.
    pub fn dependencies(&self) -> &[LockedDependency] {
        &self.dependencies
    }

    /// Locked remote plugins, sorted by name.
    pub fn plugins(&self) -> &[LockedPlugin] {
        &self.plugins
    }

    /// Locked dependency entry for `name`, if present.
    pub fn dependency(&self, name: &str) -> Option<&LockedDependency> {
        self.dependencies.iter().find(|entry| entry.name == name)
    }

    /// Locked plugin entry for `name`, if present.
    pub fn plugin(&self, name: &str) -> Option<&LockedPlugin> {
        self.plugins.iter().find(|entry| entry.name == name)
    }
}

/// Removes a temporary lockfile unless [`Self::commit`] disarms it.
struct PartialLockfile {
    path: Option<PathBuf>,
}

impl PartialLockfile {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn commit(mut self) {
        self.path = None;
    }
}

impl Drop for PartialLockfile {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}
