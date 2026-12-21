use super::{PluginCache, PluginRequest};
use crate::library::discovery::LoadedManifest;
use crate::library::error::LibraryError;
use crate::library::manifest::PluginSpec;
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

    /// Resolves `key` when a manifest declares it.
    ///
    /// Built-in targets and undeclared keys return `Ok(None)` so the caller can
    /// keep the host `PATH` lookup. Conflicting declarations are an error.
    pub(crate) fn resolve(
        &self,
        cache: &PluginCache,
        key: &str,
    ) -> Result<Option<PathBuf>, LibraryError> {
        if !matches!(
            crate::jsonrpc::Plugin::from(key),
            crate::jsonrpc::Plugin::Custom(_)
        ) {
            return Ok(None);
        }
        let Some(bindings) = self.by_key.get(key) else {
            return Ok(None);
        };
        let selected = self.select(key, bindings)?;
        let path = cache.ensure(&PluginRequest::new(key, &selected.dir, &selected.spec))?;
        Ok(Some(path))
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
}

impl PluginSession {
    /// Session over the plugins declared by `manifests`.
    pub(crate) fn from_manifests(manifests: &[LoadedManifest]) -> Self {
        Self {
            bindings: PluginBindings::from_manifests(manifests),
            cache: PluginCache::new(),
        }
    }

    /// Executable for `key`, or `None` when the command should use `PATH`.
    pub(crate) fn executable(&self, key: &str) -> Result<Option<PathBuf>, LibraryError> {
        self.bindings.resolve(&self.cache, key)
    }
}
