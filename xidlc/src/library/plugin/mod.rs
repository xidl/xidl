//! External and community plugin resolution.
//!
//! A `[plugins]` entry is resolved only when a command asks for that key.
//! Release binaries are verified against their `.sha256` sidecar and cached
//! under `$XIDL_HOME/plugins/<host>/<owner>/<repo>/<tag>/<bin>`.

mod bindings;
mod checksum;
mod install;
mod source;

#[cfg(test)]
pub(crate) use bindings::PluginBindings;
pub(crate) use bindings::PluginSession;
#[cfg(test)]
pub(crate) use checksum::Checksum;
pub use source::{GithubPluginSource, PluginArchive, PluginDownload, PluginSource};

use crate::library::error::LibraryError;
use crate::library::home::CacheHome;
use crate::library::manifest::{PluginPin, PluginRepo, PluginSpec};
use install::{Download, PluginInstaller};
use semver::{Version, VersionReq};
use std::path::{Path, PathBuf};

/// Directory of the plugin cache, relative to the xidl home.
pub const PLUGIN_DIR: &str = "plugins";

/// Plugin identity shared by a cache lookup and a download.
struct Release<'a> {
    plugin: &'a str,
    repo: &'a PluginRepo,
    bin: &'a str,
}

impl<'a> Release<'a> {
    /// Groups the plugin key, repository, and binary name.
    fn new(plugin: &'a str, repo: &'a PluginRepo, bin: &'a str) -> Self {
        Self { plugin, repo, bin }
    }
}

/// A plugin selected from one manifest.
pub struct PluginRequest<'a> {
    key: &'a str,
    manifest_dir: &'a Path,
    spec: &'a PluginSpec,
}

impl<'a> PluginRequest<'a> {
    /// Request to resolve `spec`, declared by the manifest in `manifest_dir`.
    pub fn new(key: &'a str, manifest_dir: &'a Path, spec: &'a PluginSpec) -> Self {
        Self {
            key,
            manifest_dir,
            spec,
        }
    }
}

/// Cache of downloaded plugin binaries, rooted at `~/.xidl/plugins`.
pub struct PluginCache {
    root: Option<PathBuf>,
    source: Box<dyn PluginSource>,
}

impl PluginCache {
    /// Cache over the default home and GitHub releases.
    pub fn new() -> Self {
        Self {
            root: CacheHome::dir(PLUGIN_DIR),
            source: Box::new(GithubPluginSource::new()),
        }
    }

    /// Cache rooted at `root` that reads releases from `source`.
    pub fn with_root(root: PathBuf, source: Box<dyn PluginSource>) -> Self {
        Self {
            root: Some(root),
            source,
        }
    }

    /// Executable file name for `bin` on this platform.
    pub(crate) fn executable_name(bin: &str) -> String {
        if cfg!(windows) {
            format!("{bin}.exe")
        } else {
            bin.to_string()
        }
    }

    /// Resolves `request` to an executable path.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Plugin`] when a download, checksum, archive, or
    /// local path fails, and [`LibraryError::CacheRoot`] when a download has
    /// nowhere to go.
    pub fn ensure(&self, request: &PluginRequest<'_>) -> Result<PathBuf, LibraryError> {
        match request.spec {
            PluginSpec::Path { path } => self.local(request.key, request.manifest_dir, path),
            PluginSpec::Community { bin, pin } => {
                let repo = PluginRepo::community();
                self.community(Release::new(request.key, &repo, bin), pin)
            }
            PluginSpec::Github { repo, tag, bin } => {
                self.pinned(Release::new(request.key, repo, bin), tag)
            }
        }
    }

    /// Cache root, when the process has a home directory.
    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// Release source used for downloads.
    pub(crate) fn source(&self) -> &dyn PluginSource {
        self.source.as_ref()
    }

    /// Rewrites `err` so it names `plugin`.
    pub(crate) fn annotate(plugin: &str, err: LibraryError) -> LibraryError {
        match err {
            LibraryError::Plugin { reason, .. } => LibraryError::plugin(plugin, reason),
            other => LibraryError::plugin(plugin, other.to_string()),
        }
    }

    /// Resolves a local executable relative to the manifest directory.
    fn local(
        &self,
        plugin: &str,
        manifest_dir: &Path,
        path: &str,
    ) -> Result<PathBuf, LibraryError> {
        let resolved = manifest_dir.join(path);
        if !resolved.is_file() {
            return Err(LibraryError::plugin(
                plugin,
                format!(
                    "local plugin binary does not exist at {}",
                    resolved.display()
                ),
            ));
        }
        // A bare file name is a PATH lookup. Spawn needs an absolute path.
        std::fs::canonicalize(&resolved).map_err(|source| {
            LibraryError::plugin(
                plugin,
                format!(
                    "cannot resolve local plugin {}: {source}",
                    resolved.display()
                ),
            )
        })
    }

    /// Resolves a community shorthand to a cached or downloaded binary.
    fn community(&self, release: Release<'_>, pin: &PluginPin) -> Result<PathBuf, LibraryError> {
        match pin {
            PluginPin::Exact(version) => self.pinned(release, &format!("v{version}")),
            PluginPin::Requirement(requirement) => {
                if let Some(cached) =
                    self.cached_requirement(release.repo, requirement, release.bin)
                {
                    return Ok(cached);
                }
                let tag = self.newest_tag(release.plugin, release.repo, requirement)?;
                self.pinned(release, &tag)
            }
        }
    }

    /// Returns the cached tag or installs that exact release.
    fn pinned(&self, release: Release<'_>, tag: &str) -> Result<PathBuf, LibraryError> {
        if let Some(cached) = self.cached_tag(release.repo, tag, release.bin) {
            return Ok(cached);
        }
        PluginInstaller::new(self).download(Download {
            plugin: release.plugin,
            repo: release.repo,
            tag,
            bin: release.bin,
        })
    }

    /// Highest tag that satisfies `requirement`.
    fn newest_tag(
        &self,
        plugin: &str,
        repo: &PluginRepo,
        requirement: &VersionReq,
    ) -> Result<String, LibraryError> {
        let tags = self
            .source
            .release_tags(repo)
            .map_err(|err| Self::annotate(plugin, err))?;
        let (_, tag) = tags
            .iter()
            .filter_map(|tag| Self::version_of(tag).map(|version| (version, tag)))
            .filter(|(version, _)| requirement.matches(version))
            .max_by(|(left, _), (right, _)| left.cmp(right))
            .ok_or_else(|| {
                LibraryError::plugin(
                    plugin,
                    format!("no {} release satisfies `{requirement}`", repo.slug()),
                )
            })?;
        Ok(tag.clone())
    }

    /// Cached binary for an exact tag, when it is already installed.
    fn cached_tag(&self, repo: &PluginRepo, tag: &str, bin: &str) -> Option<PathBuf> {
        let binary = self
            .repo_dir(repo)?
            .join(tag)
            .join(Self::executable_name(bin));
        binary.is_file().then_some(binary)
    }

    /// Newest cached version that satisfies `requirement`.
    fn cached_requirement(
        &self,
        repo: &PluginRepo,
        requirement: &VersionReq,
        bin: &str,
    ) -> Option<PathBuf> {
        let entries = std::fs::read_dir(self.repo_dir(repo)?).ok()?;
        let mut best: Option<(Version, PathBuf)> = None;
        for entry in entries.flatten() {
            if !entry.path().is_dir() {
                continue;
            }
            let Some(version) = Self::version_of(&entry.file_name().to_string_lossy()) else {
                continue;
            };
            if !requirement.matches(&version) {
                continue;
            }
            let binary = entry.path().join(Self::executable_name(bin));
            if !binary.is_file() {
                continue;
            }
            if best
                .as_ref()
                .is_none_or(|(best_version, _)| version > *best_version)
            {
                best = Some((version, binary));
            }
        }
        best.map(|(_, binary)| binary)
    }

    /// Parses one leading `v`, so `v0.3.0` is `0.3.0` and `vv0.3.0` is not.
    fn version_of(tag: &str) -> Option<Version> {
        Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
    }

    /// `<root>/<host>/<owner>/<repo>`, when the cache home exists.
    fn repo_dir(&self, repo: &PluginRepo) -> Option<PathBuf> {
        self.root
            .as_ref()
            .map(|root| root.join(repo.host()).join(repo.owner()).join(repo.repo()))
    }
}

impl Default for PluginCache {
    fn default() -> Self {
        Self::new()
    }
}
