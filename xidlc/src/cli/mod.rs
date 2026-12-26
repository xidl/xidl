mod fmt;
mod generate;
mod lint;
mod lock;
mod run;
mod version;

use crate::driver;
use crate::error::IdlcError;
use crate::library::{LibraryError, LoadedManifest, Toolchain};
use clap::{Args, Parser, Subcommand};
#[cfg(test)]
use generate::GenLang;
use generate::{ArgsGen, FilesArgs};
use std::error::Error;
use std::ffi::OsString;
use std::fmt as std_fmt;
#[cfg(test)]
use std::path::PathBuf;

/// Result type returned by CLI command execution.
pub type CliResult<T> = std::result::Result<T, CliError>;

/// Error returned by [`Cli::run`], separating explicit process exit codes from compiler errors.
#[derive(Debug)]
pub enum CliError {
    /// A subcommand or delegated toolchain requested exiting with `code`.
    Exit {
        /// Non-zero process exit code.
        code: u8,
        /// Optional message printed to stderr before exiting.
        message: Option<String>,
    },
    /// Underlying compiler error.
    Idlc(Box<IdlcError>),
}

impl CliError {
    /// Creates an explicit non-zero CLI exit outcome.
    pub fn exit(code: u8, message: Option<String>) -> Self {
        Self::Exit { code, message }
    }
}

impl std_fmt::Display for CliError {
    fn fmt(&self, f: &mut std_fmt::Formatter<'_>) -> std_fmt::Result {
        match self {
            Self::Exit {
                message: Some(message),
                ..
            } => f.write_str(message),
            Self::Exit { message: None, .. } => Ok(()),
            Self::Idlc(err) => write!(f, "{err}"),
        }
    }
}

impl Error for CliError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Exit { .. } => None,
            Self::Idlc(err) => Some(err.as_ref()),
        }
    }
}

impl From<IdlcError> for CliError {
    fn from(err: IdlcError) -> Self {
        Self::Idlc(Box::new(err))
    }
}

impl From<std::io::Error> for CliError {
    fn from(err: std::io::Error) -> Self {
        Self::Idlc(Box::new(IdlcError::Io(err)))
    }
}

impl From<LibraryError> for CliError {
    fn from(err: LibraryError) -> Self {
        Self::Idlc(Box::new(IdlcError::Library(err)))
    }
}

/// Top-level command-line interface for `xidlc`.
#[derive(Debug, Parser)]
#[command(name = "xidlc", about = "XIDL Compiler", version)]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check annotation names, placement and arguments without generating files.
    Lint(lint::ArgsLint),
    Gen(ArgsGen),
    /// Resolve, update, or verify `xidl.lock` for a `xidl.toml` library.
    Lock(lock::ArgsLock),
    Version(version::ArgsVersion),
    #[command(alias = "format")]
    Fmt(fmt::ArgsFormat),
    #[command(name = "import")]
    Import(ArgsImport),
}

#[derive(Debug, Args)]
struct ArgsImport {
    #[arg(long = "out-dir", short = 'o', default_value = ".")]
    out_dir: String,
    #[command(subcommand)]
    lang: ImportLang,
}

#[derive(Debug, Subcommand)]
enum ImportLang {
    #[command(name = "openapi")]
    Openapi(FilesArgs),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolchainAction {
    Continue,
    Delegated,
}

/// Re-runs this command with a cached `xidlc` when a manifest demands one.
///
/// A `compiler` range the running binary satisfies keeps the current process;
/// otherwise the matching release is installed into the toolchain cache and
/// executed with the same arguments, mirroring its exit status back to `main`.
pub(super) fn switch_toolchain(manifests: &[LoadedManifest]) -> CliResult<ToolchainAction> {
    let toolchain = Toolchain::new();
    for loaded in manifests {
        let Some(requirement) = loaded.manifest().compiler() else {
            continue;
        };
        if let Some(binary) = toolchain.ensure(requirement)? {
            return exec_toolchain(&binary);
        }
    }
    Ok(ToolchainAction::Continue)
}

/// Executes `binary` with this command's arguments and mirrors its exit status.
fn exec_toolchain(binary: &std::path::Path) -> CliResult<ToolchainAction> {
    let args = std::env::args_os().skip(1).collect::<Vec<OsString>>();
    let status = std::process::Command::new(binary).args(args).status()?;
    match status.code() {
        Some(0) => Ok(ToolchainAction::Delegated),
        Some(code) => {
            let exit_code = u8::try_from(code).unwrap_or(1);
            Err(CliError::exit(
                if exit_code == 0 { 1 } else { exit_code },
                None,
            ))
        }
        None => Err(CliError::exit(1, None)),
    }
}

#[cfg(test)]
mod tests;
