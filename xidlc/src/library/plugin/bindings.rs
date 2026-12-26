use super::{PluginCache, PluginRequest};
use crate::library::discovery::LoadedManifest;
use crate::library::error::LibraryError;
use crate::library::lock::{LOCK_FILE_NAME, LockedPlugin, Lockfile};
use crate::library::manifest::PluginSpec;
use crate::library::toolchain::target_triple;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// One manifest's declaration of a plugin key.
struct PluginBinding {
    manifest: PathBuf,
    dir: PathBuf,
    spec: PluginSpec,
}

/// Plugin declarations collected from the manifests in one compiler run.
pub(crate) struct PluginBindings {
    by_key: BTreeMap<String, Vec<PluginBinding>>,
}

impl PluginBindings {
    /// Indexes every `[plugins]` entry in `manifests`.
    pub(crate) fn from_manifests(manifests: &[LoadedManifest]) -> Self {
        let mut by_key: BTreeMap<String, Vec<PluginBinding>> = BTreeMap::new();
        for loaded in manifests {
            for (key, spec) in loaded.manifest().plugins() {
                by_key.entry(key.clone()).or_default().push(PluginBinding {
                    manifest: loaded.path().to_path_buf(),
                    dir: loaded.dir().to_path_buf(),
                    spec: spec.clone(),
                });
            }
        }
        Self { by_key }
    }

    /// Resolves `key` when a manifest declares it, respecting sibling `xidl.lock`.
    #[cfg(test)]
    pub(crate) fn resolve(
        &self,
        cache: &PluginCache,
        key: &str,
    ) -> Result<Option<PathBuf>, LibraryError> {
        self.resolve_locked(cache, key, false)
    }

    /// Resolves `key` when a manifest declares it, enforcing `xidl.lock` when present or `locked`.
    ///
    /// Built-in targets and undeclared keys return `Ok(None)` so the caller can
    /// keep the host `PATH` lookup. Conflicting declarations are an error.
    pub(crate) fn resolve_locked(
        &self,
        cache: &PluginCache,
        key: &str,
        locked: bool,
    ) -> Result<Option<PathBuf>, LibraryError> {
        if crate::targets::Plugin::from(key).is_builtin() {
            return Ok(None);
        }
        let Some(bindings) = self.by_key.get(key) else {
            return Ok(None);
        };
        let selected = self.select(key, bindings)?;
        let request = PluginRequest::new(key, &selected.dir, &selected.spec);
        if matches!(selected.spec, PluginSpec::Path { .. }) {
            return cache.ensure(&request).map(Some);
        }
        let path = match self.locked_entry(key, bindings, locked)? {
            Some(entry) => cache.ensure_locked(&request, &entry)?,
            None => cache.ensure(&request)?,
        };
        Ok(Some(path))
    }

    /// Loads and reconciles sibling `xidl.lock` entries for a remote plugin key.
    fn locked_entry(
        &self,
        key: &str,
        bindings: &[PluginBinding],
        locked: bool,
    ) -> Result<Option<LockedPlugin>, LibraryError> {
        let mut resolved: Option<(PathBuf, LockedPlugin)> = None;
        for binding in bindings {
            let lock_path = binding.dir.join(LOCK_FILE_NAME);
            if !lock_path.is_file() {
                if locked {
                    return Err(LibraryError::lockfile(
                        &lock_path,
                        format!(
                            "lockfile is missing in `--locked` mode for plugin `{key}`; \
                             run `xidlc lock` to generate it"
                        ),
                    ));
                }
                continue;
            }
            let lockfile = Lockfile::load(&lock_path)?;
            let entry = lockfile.validate_plugin(&lock_path, key, &binding.spec)?;
            if locked {
                let triple = target_triple()
                    .map_err(|err| LibraryError::lockfile(&lock_path, err.to_string()))?;
                entry.require_checksum(&lock_path, triple)?;
            }
            if let Some((first_path, first_entry)) = &mut resolved {
                Self::merge_lock_entry(first_path, first_entry, &lock_path, entry)?;
            } else {
                resolved = Some((lock_path, entry.clone()));
            }
        }
        Ok(resolved.map(|(_, entry)| entry))
    }

    /// Merges two lockfile entries for the same plugin key, rejecting disagreements.
    fn merge_lock_entry(
        left_path: &std::path::Path,
        left: &mut LockedPlugin,
        right_path: &std::path::Path,
        right: &LockedPlugin,
    ) -> Result<(), LibraryError> {
        let plugin_name = left.name().to_string();
        let mismatch = || {
            LibraryError::lockfile(
                right_path,
                format!(
                    "lockfiles {} and {} disagree on plugin `{plugin_name}`",
                    left_path.display(),
                    right_path.display(),
                ),
            )
        };
        if left.tag() != right.tag() || left.repo() != right.repo() || left.bin() != right.bin() {
            return Err(mismatch());
        }
        for (triple, right_sha) in right.checksums() {
            if let Some(left_sha) = left.checksum_for(triple) {
                if left_sha != right_sha {
                    return Err(mismatch());
                }
            } else {
                left.insert_checksum(triple.clone(), right_sha.clone());
            }
        }
        Ok(())
    }

    /// Returns the shared declaration, or names the manifests that disagree.
    fn select<'a>(
        &self,
        key: &str,
        bindings: &'a [PluginBinding],
    ) -> Result<&'a PluginBinding, LibraryError> {
        let Some(first) = bindings.first() else {
            return Err(LibraryError::plugin(key, "has no manifest declaration"));
        };
        for binding in bindings.iter().skip(1) {
            if !Self::same(first, binding) {
                return Err(LibraryError::plugin(
                    key,
                    format!(
                        "manifests {} and {} declare conflicting `plugins.{key}` entries",
                        first.manifest.display(),
                        binding.manifest.display()
                    ),
                ));
            }
        }
        Ok(first)
    }

    /// Reports whether two declarations install the same executable.
    fn same(left: &PluginBinding, right: &PluginBinding) -> bool {
        match (&left.spec, &right.spec) {
            (PluginSpec::Path { path: left_path }, PluginSpec::Path { path: right_path }) => {
                Self::normalize_path(&left.dir.join(left_path))
                    == Self::normalize_path(&right.dir.join(right_path))
            }
            _ => left.spec == right.spec,
        }
    }

    /// Resolves symlinks and `..` when the target exists, keeping the joined
    /// path otherwise so missing paths still compare deterministically.
    fn normalize_path(path: &std::path::Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }
}

/// Bindings plus the cache used while a command resolves one plugin.
pub(crate) struct PluginSession {
    bindings: PluginBindings,
    cache: PluginCache,
    locked: bool,
}

impl PluginSession {
    /// Session over the plugins declared by `manifests`, enforcing `xidl.lock` when `locked`.
    pub(crate) fn from_manifests_locked(manifests: &[LoadedManifest], locked: bool) -> Self {
        Self {
            bindings: PluginBindings::from_manifests(manifests),
            cache: PluginCache::new(),
            locked,
        }
    }

    /// Executable for `key`, or `None` when the command should use `PATH`.
    pub(crate) fn executable(&self, key: &str) -> Result<Option<PathBuf>, LibraryError> {
        self.bindings.resolve_locked(&self.cache, key, self.locked)
    }
}
