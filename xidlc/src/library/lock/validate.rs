use super::model::{LOCK_SCHEMA_VERSION, LockedDependency, LockedPlugin, Lockfile};
use crate::library::error::LibraryError;
use crate::library::manifest::{Manifest, PluginPin, PluginRepo, PluginSpec};
use crate::library::plugin::{Checksum, PluginCache};
use std::collections::BTreeSet;
use std::path::Path;

impl LockedDependency {
    /// Validates required fields and commit SHA formatting.
    pub(super) fn validate(&self, path: &Path) -> Result<(), LibraryError> {
        if self.name.trim().is_empty() {
            return Err(LibraryError::lockfile(
                path,
                "dependency entry has an empty `name`",
            ));
        }
        if self.src.trim().is_empty() {
            return Err(LibraryError::lockfile(
                path,
                format!("dependency `{}` has an empty `src`", self.name),
            ));
        }
        if self.reference.trim().is_empty() {
            return Err(LibraryError::lockfile(
                path,
                format!("dependency `{}` has an empty `reference`", self.name),
            ));
        }
        if !Self::is_valid_commit(&self.commit) {
            return Err(LibraryError::lockfile(
                path,
                format!(
                    "dependency `{}` has invalid commit `{}`; expected a 40- or 64-char hex SHA",
                    self.name, self.commit
                ),
            ));
        }
        Ok(())
    }
}

impl LockedPlugin {
    /// Returns the archive SHA-256 for `triple` or a lockfile error naming `path`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] when `triple` has no locked checksum.
    pub fn require_checksum(&self, path: &Path, triple: &str) -> Result<&str, LibraryError> {
        self.checksum_for(triple).ok_or_else(|| {
            LibraryError::lockfile(
                path,
                format!(
                    "plugin `{}` has no locked checksum for target `{triple}`; \
                     run `xidlc lock` to update it",
                    self.name
                ),
            )
        })
    }

    /// Verifies that this locked entry matches the manifest's `spec`.
    pub(crate) fn check_spec(&self, name: &str, spec: &PluginSpec) -> Result<(), String> {
        match spec {
            PluginSpec::Path { .. } => Err(format!(
                "plugin `{name}` is a local path plugin and cannot use a lockfile entry"
            )),
            PluginSpec::Community { bin, pin } => {
                let expected_repo = PluginRepo::community().canonical();
                self.check_identity(name, &expected_repo, bin)?;
                self.check_community_pin(name, pin)
            }
            PluginSpec::Github { repo, tag, bin } => {
                let expected_repo = repo.canonical();
                self.check_identity(name, &expected_repo, bin)?;
                if self.tag != *tag {
                    return Err(format!(
                        "plugin `{name}` tag changed from `{}` to `{tag}`",
                        self.tag
                    ));
                }
                Ok(())
            }
        }
    }

    /// Checks `repo` and `bin` identity against expected manifest values.
    fn check_identity(&self, name: &str, repo: &str, bin: &str) -> Result<(), String> {
        if self.repo != repo {
            return Err(format!(
                "plugin `{name}` repo changed from `{}` to `{repo}`",
                self.repo
            ));
        }
        if self.bin != bin {
            return Err(format!(
                "plugin `{name}` binary changed from `{}` to `{bin}`",
                self.bin
            ));
        }
        Ok(())
    }

    /// Checks `tag` against an exact version or semver requirement.
    fn check_community_pin(&self, name: &str, pin: &PluginPin) -> Result<(), String> {
        match pin {
            PluginPin::Exact(version) => {
                let expected_tag = format!("v{version}");
                if self.tag != expected_tag {
                    return Err(format!(
                        "plugin `{name}` tag `{}` does not match pinned version `{expected_tag}`",
                        self.tag
                    ));
                }
                Ok(())
            }
            PluginPin::Requirement(requirement) => {
                let matches = PluginCache::version_of(&self.tag)
                    .is_some_and(|version| requirement.matches(&version));
                if !matches {
                    return Err(format!(
                        "plugin `{name}` tag `{}` does not satisfy requirement `{requirement}`",
                        self.tag
                    ));
                }
                Ok(())
            }
        }
    }

    /// Validates required fields, safe cache path segments, and checksum formats.
    pub(super) fn validate(&self, path: &Path) -> Result<(), LibraryError> {
        if self.name.trim().is_empty() {
            return Err(LibraryError::lockfile(
                path,
                "plugin entry has an empty `name`",
            ));
        }
        if self.repo.trim().is_empty() {
            return Err(LibraryError::lockfile(
                path,
                format!("plugin `{}` has an empty `repo`", self.name),
            ));
        }
        if PluginSpec::unsafe_name(&self.bin) {
            return Err(LibraryError::lockfile(
                path,
                format!("plugin `{}` has invalid binary `{}`", self.name, self.bin),
            ));
        }
        if PluginSpec::unsafe_name(&self.tag) {
            return Err(LibraryError::lockfile(
                path,
                format!("plugin `{}` has invalid tag `{}`", self.name, self.tag),
            ));
        }
        for (triple, digest) in &self.checksums {
            if triple.trim().is_empty() {
                return Err(LibraryError::lockfile(
                    path,
                    format!("plugin `{}` has an empty checksum target triple", self.name),
                ));
            }
            if !Checksum::is_valid_digest(digest) {
                return Err(LibraryError::lockfile(
                    path,
                    format!(
                        "plugin `{}` checksum for `{triple}` is not a 64-char SHA-256 digest",
                        self.name
                    ),
                ));
            }
        }
        Ok(())
    }
}

impl Lockfile {
    /// Verifies that locked dependencies match every remote dependency in `manifest`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] naming every missing, extra, or changed
    /// dependency entry.
    pub fn validate_dependencies(
        &self,
        path: &Path,
        manifest: &Manifest,
    ) -> Result<(), LibraryError> {
        let drifts = self.collect_dependency_drifts(manifest);
        Self::finish_validation(path, drifts)
    }

    /// Verifies that locked plugins match every remote plugin in `manifest`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] naming every missing, extra, or changed
    /// plugin entry.
    pub fn validate_plugins(&self, path: &Path, manifest: &Manifest) -> Result<(), LibraryError> {
        let drifts = self.collect_plugin_drifts(manifest);
        Self::finish_validation(path, drifts)
    }

    /// Verifies that this lockfile matches all remote dependencies and plugins in `manifest`.
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] listing all detected drifts.
    pub fn validate_manifest(&self, path: &Path, manifest: &Manifest) -> Result<(), LibraryError> {
        let mut drifts = self.collect_dependency_drifts(manifest);
        drifts.extend(self.collect_plugin_drifts(manifest));
        Self::finish_validation(path, drifts)
    }

    /// Validates one plugin entry against `spec` and returns the matching [`LockedPlugin`].
    ///
    /// # Errors
    ///
    /// Returns [`LibraryError::Lockfile`] when the plugin is missing or drifted.
    pub fn validate_plugin(
        &self,
        path: &Path,
        name: &str,
        spec: &PluginSpec,
    ) -> Result<&LockedPlugin, LibraryError> {
        let Some(entry) = self.plugin(name) else {
            return Err(LibraryError::lockfile(
                path,
                format!("plugin `{name}` is missing from lockfile; run `xidlc lock` to update it"),
            ));
        };
        if let Err(reason) = entry.check_spec(name, spec) {
            return Err(LibraryError::lockfile(
                path,
                format!("{reason}; run `xidlc lock` to update it"),
            ));
        }
        Ok(entry)
    }

    /// Validates schema version, entry uniqueness, and field invariants.
    pub(super) fn validate_structure(&self, path: &Path) -> Result<(), LibraryError> {
        if self.version != LOCK_SCHEMA_VERSION {
            return Err(LibraryError::lockfile(
                path,
                format!(
                    "unsupported lockfile version {}; expected {LOCK_SCHEMA_VERSION}",
                    self.version
                ),
            ));
        }
        let mut dep_names = BTreeSet::new();
        for dependency in &self.dependencies {
            dependency.validate(path)?;
            if !dep_names.insert(dependency.name.as_str()) {
                return Err(LibraryError::lockfile(
                    path,
                    format!("duplicate dependency `{}` in lockfile", dependency.name),
                ));
            }
        }
        let mut plugin_names = BTreeSet::new();
        for plugin in &self.plugins {
            plugin.validate(path)?;
            if !plugin_names.insert(plugin.name.as_str()) {
                return Err(LibraryError::lockfile(
                    path,
                    format!("duplicate plugin `{}` in lockfile", plugin.name),
                ));
            }
        }
        Ok(())
    }

    /// Collects drift descriptions for remote `[dependencies]`.
    fn collect_dependency_drifts(&self, manifest: &Manifest) -> Vec<String> {
        let mut drifts = Vec::new();
        let mut remote_names = BTreeSet::new();
        for (name, dependency) in manifest.dependencies() {
            let Some((src, revision)) = dependency.git() else {
                continue;
            };
            remote_names.insert(name.as_str());
            let Some(locked) = self.dependency(name) else {
                drifts.push(format!("dependency `{name}` is missing from lockfile"));
                continue;
            };
            if locked.src != src {
                drifts.push(format!(
                    "dependency `{name}` source changed from `{}` to `{src}`",
                    locked.src
                ));
            }
            if locked.reference != revision.as_str() {
                drifts.push(format!(
                    "dependency `{name}` reference changed from `{}` to `{}`",
                    locked.reference,
                    revision.as_str()
                ));
            }
        }
        for locked in &self.dependencies {
            if !remote_names.contains(locked.name.as_str()) {
                drifts.push(format!(
                    "dependency `{}` is locked but not a Git dependency in xidl.toml",
                    locked.name
                ));
            }
        }
        drifts
    }

    /// Collects drift descriptions for remote `[plugins]`.
    fn collect_plugin_drifts(&self, manifest: &Manifest) -> Vec<String> {
        let mut drifts = Vec::new();
        let mut remote_names = BTreeSet::new();
        for (name, spec) in manifest.plugins() {
            if matches!(spec, PluginSpec::Path { .. }) {
                continue;
            }
            remote_names.insert(name.as_str());
            let Some(locked) = self.plugin(name) else {
                drifts.push(format!("plugin `{name}` is missing from lockfile"));
                continue;
            };
            if let Err(reason) = locked.check_spec(name, spec) {
                drifts.push(reason);
            }
        }
        for locked in &self.plugins {
            if !remote_names.contains(locked.name.as_str()) {
                drifts.push(format!(
                    "plugin `{}` is locked but not a remote plugin in xidl.toml",
                    locked.name
                ));
            }
        }
        drifts
    }

    /// Converts collected drift strings into `Ok(())` or a single lockfile error.
    fn finish_validation(path: &Path, drifts: Vec<String>) -> Result<(), LibraryError> {
        if drifts.is_empty() {
            return Ok(());
        }
        Err(LibraryError::lockfile(
            path,
            format!("{}; run `xidlc lock` to update it", drifts.join("; ")),
        ))
    }
}
