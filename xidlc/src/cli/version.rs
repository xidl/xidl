use super::{CliError, CliResult, ToolchainAction, switch_toolchain};
use crate::version_lock::VersionArtifact;
use clap::{Args, Subcommand, ValueEnum};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Args)]
pub(super) struct ArgsVersion {
    #[command(subcommand)]
    pub(super) command: VersionCommand,
}

#[derive(Debug, Subcommand)]
pub(super) enum VersionCommand {
    Diff(ArgsVersionDiff),
    /// Write a version lock file with stable per-version fingerprints.
    Lock(ArgsVersionLock),
    /// Verify that frozen versions in the lock file have not changed.
    Check(ArgsVersionCheck),
}

#[derive(Debug, Args)]
pub(super) struct ArgsVersionDiff {
    /// Earlier version member name or display value.
    pub(super) from: String,
    /// Later version member name or display value.
    pub(super) to: String,
    /// Versioned IDL contract.
    pub(super) idl: PathBuf,
}

#[derive(Debug, Args)]
struct ArgsSelectedVersions {
    /// Select version values as a JSON array. Lock replaces the stored set, including with [].
    #[arg(long = "versions", value_name = "JSON_ARRAY", value_parser = ArgsSelectedVersions::parse)]
    values: Option<BTreeSet<String>>,
    /// Request evidence from the generated artifact.
    #[arg(long, value_enum)]
    artifact: Option<ArgsVersionArtifact>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ArgsVersionArtifact {
    #[value(name = "openapi")]
    OpenApi,
}

impl From<ArgsVersionArtifact> for VersionArtifact {
    fn from(artifact: ArgsVersionArtifact) -> Self {
        match artifact {
            ArgsVersionArtifact::OpenApi => Self::OpenApi,
        }
    }
}

impl ArgsSelectedVersions {
    fn parse(value: &str) -> Result<BTreeSet<String>, serde_json::Error> {
        serde_json::from_str(value)
    }
}

#[derive(Debug, Args)]
pub(super) struct ArgsVersionLock {
    /// Lock file path (defaults to `<idl_stem>.versions.lock.json` next to the IDL file).
    #[arg(long = "lock-file", short = 'l', value_name = "PATH")]
    pub(super) lock_file: Option<PathBuf>,
    /// Overwrite existing locked fingerprints when a frozen version changed.
    #[arg(long = "force", default_value_t = false)]
    pub(super) force: bool,
    #[command(flatten)]
    versions: ArgsSelectedVersions,
    /// Versioned IDL contract.
    pub(super) idl: PathBuf,
}

#[derive(Debug, Args)]
pub(super) struct ArgsVersionCheck {
    /// Lock file path (defaults to `<idl_stem>.versions.lock.json` next to the IDL file).
    #[arg(long = "lock-file", short = 'l', value_name = "PATH")]
    pub(super) lock_file: Option<PathBuf>,
    #[command(flatten)]
    versions: ArgsSelectedVersions,
    /// Versioned IDL contract.
    pub(super) idl: PathBuf,
}

impl ArgsVersion {
    /// Executes the selected `xidlc version` subcommand.
    pub(super) fn execute(self) -> CliResult<()> {
        match self.command {
            VersionCommand::Diff(args) => Self::run_diff(args),
            VersionCommand::Lock(args) => Self::run_lock(args),
            VersionCommand::Check(args) => Self::run_check(args),
        }
    }

    fn switch_toolchain_for(label: &str, idl: &Path) -> CliResult<ToolchainAction> {
        let manifests = crate::library::LibraryLoader::new()
            .discover(&[idl.to_path_buf()])
            .map_err(|error| {
                CliError::exit(
                    2,
                    Some(format!("{label}: contract '{}': {error}", idl.display())),
                )
            })?;
        match switch_toolchain(&manifests) {
            Ok(action) => Ok(action),
            Err(CliError::Exit { code, message }) => Err(CliError::exit(code, message)),
            Err(CliError::Idlc(error)) => Err(CliError::exit(
                2,
                Some(format!("{label}: contract '{}': {error}", idl.display())),
            )),
        }
    }

    fn run_diff(args: ArgsVersionDiff) -> CliResult<()> {
        if Self::switch_toolchain_for("version diff", &args.idl)? == ToolchainAction::Delegated {
            return Ok(());
        }
        match crate::version_diff::VersionDiff::from_file(&args.idl)
            .and_then(|diff| diff.compare(&args.from, &args.to))
        {
            Ok(Some(diff)) => {
                let mut output = std::io::stdout().lock();
                output
                    .write_all(diff.as_bytes())
                    .and_then(|_| output.flush())
                    .map_err(|error| {
                        CliError::exit(
                            2,
                            Some(format!(
                                "version diff: cannot write output for '{}': {error}",
                                args.idl.display()
                            )),
                        )
                    })?;
                Err(CliError::exit(1, None))
            }
            Ok(None) => Ok(()),
            Err(error) => Err(CliError::exit(
                2,
                Some(format!(
                    "version diff: contract '{}': {error}",
                    args.idl.display()
                )),
            )),
        }
    }

    fn run_lock(args: ArgsVersionLock) -> CliResult<()> {
        if Self::switch_toolchain_for("version lock", &args.idl)? == ToolchainAction::Delegated {
            return Ok(());
        }
        let lock_path = args
            .lock_file
            .unwrap_or_else(|| crate::version_lock::VersionLock::default_lock_path(&args.idl));
        match crate::version_lock::VersionLock::from_file(&args.idl).and_then(|lock| {
            lock.with_versions(args.versions.values)
                .with_artifact(args.versions.artifact.map(Into::into))
                .write_lock(&lock_path, args.force)
        }) {
            Ok(report) if report.is_written() => Ok(()),
            Ok(report) => Err(CliError::exit(
                1,
                Some(report.render_drifts(&args.idl).trim_end().to_string()),
            )),
            Err(error) => Err(CliError::exit(
                2,
                Some(format!(
                    "version lock: contract '{}': {error}",
                    args.idl.display()
                )),
            )),
        }
    }

    fn run_check(args: ArgsVersionCheck) -> CliResult<()> {
        if Self::switch_toolchain_for("version check", &args.idl)? == ToolchainAction::Delegated {
            return Ok(());
        }
        let lock_path = args
            .lock_file
            .unwrap_or_else(|| crate::version_lock::VersionLock::default_lock_path(&args.idl));
        match crate::version_lock::VersionLock::from_file(&args.idl).and_then(|lock| {
            lock.with_versions(args.versions.values)
                .with_artifact(args.versions.artifact.map(Into::into))
                .check(&lock_path)
        }) {
            Ok(report) if report.is_clean() => Ok(()),
            Ok(report) => Err(CliError::exit(
                1,
                Some(report.render(&args.idl, &lock_path).trim_end().to_string()),
            )),
            Err(error) => Err(CliError::exit(
                2,
                Some(format!(
                    "version check: contract '{}': {error}",
                    args.idl.display()
                )),
            )),
        }
    }
}
