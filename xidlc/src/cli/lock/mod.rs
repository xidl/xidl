use super::{CliError, CliResult, ToolchainAction, switch_toolchain};
use crate::library::{LibraryError, LoadedManifest, LockResolver, MANIFEST_FILE_NAME};
use clap::Args;
use std::path::PathBuf;

/// Command-line arguments for `xidlc lock`.
#[derive(Debug, Args)]
pub(super) struct ArgsLock {
    /// Verify `xidl.lock` matches `xidl.toml` without modifying it.
    #[arg(long = "check", default_value_t = false, conflicts_with = "update")]
    pub(super) check: bool,
    /// Re-resolve tags and version ranges to the newest matching releases.
    #[arg(long = "update", default_value_t = false, conflicts_with = "check")]
    pub(super) update: bool,
    /// Path to a library directory or `xidl.toml` manifest.
    #[arg(default_value = ".")]
    pub(super) path: PathBuf,
}

impl ArgsLock {
    /// Executes `xidlc lock`, `xidlc lock --check`, or `xidlc lock --update`.
    pub(super) fn execute(self) -> CliResult<()> {
        let loaded = self.discover_manifest()?;
        if switch_toolchain(std::slice::from_ref(&loaded))? == ToolchainAction::Delegated {
            return Ok(());
        }
        let resolver = LockResolver::new();
        if self.check {
            return match resolver.check(&loaded) {
                Ok(()) => Ok(()),
                Err(err @ LibraryError::Lockfile { .. }) => {
                    Err(CliError::exit(1, Some(err.to_string())))
                }
                Err(err) => Err(err.into()),
            };
        }
        if self.update {
            resolver.update(&loaded)?;
        } else {
            resolver.lock(&loaded)?;
        }
        Ok(())
    }

    /// Discovers the manifest at `self.path` or returns a clear lockfile error.
    fn discover_manifest(&self) -> Result<LoadedManifest, LibraryError> {
        LoadedManifest::discover(&self.path)?.ok_or_else(|| {
            let expected = if self.path.is_dir() {
                self.path.join(MANIFEST_FILE_NAME)
            } else {
                self.path.clone()
            };
            LibraryError::lockfile(
                expected,
                format!(
                    "no `{MANIFEST_FILE_NAME}` manifest found at {}",
                    self.path.display()
                ),
            )
        })
    }
}

#[cfg(test)]
mod tests;
