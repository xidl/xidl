use super::model::{LockedDependency, LockedPlugin, Lockfile};
use crate::library::discovery::LoadedManifest;
use crate::library::error::LibraryError;
use crate::library::package::PackageStore;
use crate::library::plugin::PluginCache;
use std::path::Path;

/// Resolves, updates, and verifies `xidl.lock` files against `xidl.toml`.
pub struct LockResolver {
    packages: PackageStore,
    plugins: PluginCache,
}

impl LockResolver {
    /// Creates a resolver backed by the default package and plugin caches.
    pub fn new() -> Self {
        Self {
            packages: PackageStore::new(),
            plugins: PluginCache::new(),
        }
    }

    /// Creates a resolver backed by custom `packages` and `plugins` stores.
    pub fn with_stores(packages: PackageStore, plugins: PluginCache) -> Self {
        Self { packages, plugins }
    }

    /// Resolves `loaded`, merges existing entries and platform checksums, and writes `xidl.lock`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] when an existing lockfile cannot be
    /// parsed or written, and fetch/plugin errors when resolution fails.
    pub fn lock(&self, loaded: &LoadedManifest) -> Result<Lockfile, LibraryError> {
        self.resolve_and_write(loaded, false)
    }

    /// Re-resolves every remote dependency and plugin from scratch and rewrites `xidl.lock`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Fetch`], [`LibraryError::Plugin`], or
    /// [`LibraryError::Lockfile`] when resolution or writing fails.
    pub fn update(&self, loaded: &LoadedManifest) -> Result<Lockfile, LibraryError> {
        self.resolve_and_write(loaded, true)
    }

    /// Checks that `xidl.lock` exists, parses cleanly, and matches `loaded`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] when the lockfile is missing,
    /// malformed, or out of sync with `xidl.toml`.
    pub fn check(&self, loaded: &LoadedManifest) -> Result<(), LibraryError> {
        let lock_path = loaded.lock_path();
        if !lock_path.is_file() {
            return Err(LibraryError::lockfile(
                &lock_path,
                "lockfile is missing; run `xidlc lock` to generate it",
            ));
        }
        let lockfile = Lockfile::load(&lock_path)?;
        lockfile.validate_manifest(&lock_path, loaded.manifest())
    }

    /// Resolves all remote dependencies and plugins and atomically writes `xidl.lock`.
    fn resolve_and_write(
        &self,
        loaded: &LoadedManifest,
        update: bool,
    ) -> Result<Lockfile, LibraryError> {
        let lock_path = loaded.lock_path();
        let existing = if !update && lock_path.is_file() {
            Some(Lockfile::load(&lock_path)?)
        } else {
            None
        };
        let dependencies = self.resolve_dependencies(loaded, existing.as_ref(), update)?;
        let plugins = self.resolve_plugins(loaded, existing.as_ref())?;
        let lockfile = Lockfile::new(dependencies, plugins);
        lockfile.write_atomic(&lock_path)?;
        Ok(lockfile)
    }

    /// Resolves remote Git dependencies for `loaded`.
    fn resolve_dependencies(
        &self,
        loaded: &LoadedManifest,
        existing: Option<&Lockfile>,
        update: bool,
    ) -> Result<Vec<LockedDependency>, LibraryError> {
        let lock_path = loaded.lock_path();
        let mut locked = Vec::new();
        for (name, dependency) in loaded.manifest().dependencies() {
            let Some((src, revision)) = dependency.git() else {
                continue;
            };
            if let Some(prev) = existing.and_then(|lock| lock.dependency(name))
                && prev.src() == src
                && prev.reference() == revision.as_str()
            {
                locked.push(prev.clone());
                continue;
            }
            let commit = if update {
                self.packages.refresh_commit(name, dependency)?
            } else {
                self.packages.resolve_commit(name, dependency)?
            };
            Self::validate_commit(&lock_path, name, &commit)?;
            locked.push(LockedDependency::new(name, src, revision.as_str(), commit));
        }
        Ok(locked)
    }

    /// Resolves remote plugins for `loaded`, preserving compatible checksums from `existing`.
    fn resolve_plugins(
        &self,
        loaded: &LoadedManifest,
        existing: Option<&Lockfile>,
    ) -> Result<Vec<LockedPlugin>, LibraryError> {
        let mut locked = Vec::new();
        for (name, spec) in loaded.manifest().plugins() {
            let previous = existing.and_then(|lock| lock.plugin(name));
            if let Some(entry) = self.plugins.resolve_lock_entry(name, spec, previous)? {
                locked.push(entry);
            }
        }
        Ok(locked)
    }

    /// Ensures a fetched dependency produced a full hexadecimal commit SHA.
    fn validate_commit(path: &Path, name: &str, commit: &str) -> Result<(), LibraryError> {
        if LockedDependency::is_valid_commit(commit) {
            return Ok(());
        }
        Err(LibraryError::lockfile(
            path,
            format!(
                "dependency `{name}` resolved to invalid commit `{commit}`; \
                 expected a 40- or 64-char hex SHA"
            ),
        ))
    }
}

impl Default for LockResolver {
    fn default() -> Self {
        Self::new()
    }
}
