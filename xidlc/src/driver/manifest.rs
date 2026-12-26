use super::{ArgsGenerate, Driver};
use crate::error::{IdlcError, IdlcResult};
use crate::library::{GenerateTarget, LibraryLoader, LoadedManifest, ResolvedInputs};
use crate::targets::Plugin;
use std::path::{Path, PathBuf};

/// Multi-target generation request driven by `[[generate]]` entries in `xidl.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestGenerate {
    /// Path to `xidl.toml` or the directory containing it.
    pub manifest: PathBuf,
    /// Optional base directory overriding relative `out_dir` paths.
    pub out_dir: Option<PathBuf>,
    /// Run generation without writing output files.
    pub dry_run: bool,
    /// Require an up-to-date `xidl.lock` for remote dependencies and plugins.
    pub locked: bool,
    /// Optional filter restricting execution to matching `[[generate]]` entries.
    pub targets: Vec<String>,
    /// Optional single API version override applied to every selected target.
    pub api_version: Option<String>,
    /// Optional multi-version override applied to every selected target.
    pub api_versions: Option<String>,
}

impl ManifestGenerate {
    /// Creates a manifest generation request targeting `manifest`.
    pub fn new(manifest: impl Into<PathBuf>) -> Self {
        Self {
            manifest: manifest.into(),
            out_dir: None,
            dry_run: false,
            locked: false,
            targets: Vec::new(),
            api_version: None,
            api_versions: None,
        }
    }

    /// Sets an optional base output directory override for relative `out_dir` entries.
    pub fn with_out_dir(mut self, out_dir: Option<PathBuf>) -> Self {
        self.out_dir = out_dir;
        self
    }

    /// Sets whether generation should skip writing output files.
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Requires an up-to-date `xidl.lock` for remote dependencies and plugins.
    pub fn with_locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// Restricts generation to `[[generate]]` entries matching `targets`.
    pub fn with_targets(mut self, targets: Vec<String>) -> Self {
        self.targets = targets;
        self
    }

    /// Sets a single API version override applied to every selected target.
    pub fn with_api_version(mut self, version: Option<String>) -> Self {
        self.api_version = version;
        self
    }

    /// Sets a multi-version override (`v1,v2` or `*`) applied to every selected target.
    pub fn with_api_versions(mut self, versions: Option<String>) -> Self {
        self.api_versions = versions;
        self
    }
}

/// Executes declarative `[[generate]]` targets for a loaded `xidl.toml` manifest.
pub(super) struct ManifestGenerator {
    request: ManifestGenerate,
}

impl ManifestGenerator {
    /// Wraps `request` for execution.
    pub(super) fn new(request: ManifestGenerate) -> Self {
        Self { request }
    }

    /// Discovers the manifest at `request.manifest` and runs all selected targets.
    pub(super) fn run(self) -> IdlcResult<()> {
        let loaded = LoadedManifest::require(&self.request.manifest)?;
        self.run_loaded(loaded)
    }

    /// Resolves inputs once for `loaded` and runs all selected targets.
    pub(super) fn run_loaded(self, loaded: LoadedManifest) -> IdlcResult<()> {
        self.validate_version_overrides()?;
        let selected = self.select_targets(&loaded)?;
        let resolved = LibraryLoader::new()
            .with_locked(self.request.locked)
            .resolve(&[loaded.path().to_path_buf()])?;
        self.execute(&loaded, &selected, resolved)
    }

    /// Runs all selected targets for `loaded` using pre-resolved inputs and mounts.
    pub(super) fn run_resolved(
        self,
        loaded: LoadedManifest,
        resolved: ResolvedInputs,
    ) -> IdlcResult<()> {
        self.validate_version_overrides()?;
        let selected = self.select_targets(&loaded)?;
        self.execute(&loaded, &selected, resolved)
    }

    fn execute(
        &self,
        loaded: &LoadedManifest,
        selected: &[&GenerateTarget],
        resolved: ResolvedInputs,
    ) -> IdlcResult<()> {
        resolved.check_compiler()?;
        for target in selected {
            let args = self.build_args(loaded, target);
            Driver::run_resolved(args, resolved.clone())?;
        }
        Ok(())
    }

    fn validate_version_overrides(&self) -> IdlcResult<()> {
        if self.request.api_version.is_some() && self.request.api_versions.is_some() {
            return Err(IdlcError::contract(
                "manifest generation: cannot set both `api_version` and `api_versions`",
            ));
        }
        if self
            .request
            .api_version
            .as_deref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(IdlcError::contract(
                "manifest generation: `api_version` override must not be empty",
            ));
        }
        if self
            .request
            .api_versions
            .as_deref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(IdlcError::contract(
                "manifest generation: `api_versions` override must not be empty",
            ));
        }
        Ok(())
    }

    fn select_targets<'a>(
        &self,
        loaded: &'a LoadedManifest,
    ) -> IdlcResult<Vec<&'a GenerateTarget>> {
        let declared = loaded.manifest().generate();
        if declared.is_empty() {
            return Err(IdlcError::contract(format!(
                "manifest {} declares no `[[generate]]` targets",
                loaded.path().display()
            )));
        }
        if self.request.targets.is_empty() {
            return Ok(declared.iter().collect());
        }
        for filter in &self.request.targets {
            if !declared
                .iter()
                .any(|entry| Self::matches_filter(entry, filter))
            {
                return Err(IdlcError::contract(format!(
                    "manifest {}: target `{filter}` matches no `[[generate]]` entry",
                    loaded.path().display()
                )));
            }
        }
        Ok(declared
            .iter()
            .filter(|entry| {
                self.request
                    .targets
                    .iter()
                    .any(|filter| Self::matches_filter(entry, filter))
            })
            .collect())
    }

    fn matches_filter(entry: &GenerateTarget, filter: &str) -> bool {
        let trimmed = filter.trim();
        if trimmed.is_empty() {
            return false;
        }
        entry.target() == trimmed
            || Plugin::from_name(entry.target()).canonical_name()
                == Plugin::from_name(trimmed).canonical_name()
    }

    fn resolve_out_dir(&self, loaded: &LoadedManifest, target: &GenerateTarget) -> PathBuf {
        let declared = Path::new(target.out_dir());
        if declared.is_absolute() {
            declared.to_path_buf()
        } else if let Some(base) = &self.request.out_dir {
            base.join(declared)
        } else {
            loaded.dir().join(declared)
        }
    }

    fn resolve_api_versions(&self, target: &GenerateTarget) -> (Option<String>, Option<String>) {
        if let Some(version) = &self.request.api_version {
            (Some(version.trim().to_string()), None)
        } else if let Some(versions) = &self.request.api_versions {
            (None, Some(versions.trim().to_string()))
        } else {
            (
                target.api_version().map(str::to_owned),
                target.api_versions().map(str::to_owned),
            )
        }
    }

    fn build_args(&self, loaded: &LoadedManifest, target: &GenerateTarget) -> ArgsGenerate {
        let canonical_lang = Plugin::from_name(target.target())
            .canonical_name()
            .to_owned();
        let out_dir = self.resolve_out_dir(loaded, target);
        let (client, server) = target.resolved_client_server();
        let (api_version, api_versions) = self.resolve_api_versions(target);
        let mut args = ArgsGenerate::new(
            canonical_lang,
            out_dir.to_string_lossy().into_owned(),
            vec![loaded.path().to_path_buf()],
        )
        .with_client(client)
        .with_server(server)
        .with_mock(target.mock())
        .with_dry_run(self.request.dry_run)
        .with_api_version(api_version)
        .with_api_versions(api_versions);

        for (key, value) in target.options() {
            args = args.with_target_option(key.clone(), value.clone());
        }
        args
    }
}
