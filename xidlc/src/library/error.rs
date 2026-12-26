use super::manifest::{MANIFEST_FILE_NAME, ManifestError};
use std::error::Error;
use std::fmt;
use std::path::PathBuf;

/// Errors raised while resolving `xidl.toml` libraries.
#[derive(Debug)]
pub enum LibraryError {
    /// A manifest could not be read or validated.
    Manifest(ManifestError),
    /// No `xidl.toml` manifest was found at the requested path.
    ManifestNotFound {
        /// Path that was searched for a manifest.
        path: PathBuf,
    },
    /// A file or directory could not be read or written.
    Io {
        /// Path the operation targeted.
        path: PathBuf,
        /// Underlying IO failure.
        source: std::io::Error,
    },
    /// A dependency `src` could not be interpreted.
    Source {
        /// Dependency name.
        name: String,
        /// Declared source.
        src: String,
        /// Why the source was rejected.
        reason: String,
    },
    /// A dependency package could not be materialized.
    Fetch {
        /// Dependency name.
        name: String,
        /// Declared source.
        src: String,
        /// Why the fetch failed.
        reason: String,
    },
    /// A local dependency path could not be used as a mount.
    PathDependency {
        /// Dependency name.
        name: String,
        /// Resolved path named by the dependency.
        path: PathBuf,
        /// Why the path was rejected.
        reason: String,
    },
    /// An external command required for resolution failed.
    Command {
        /// Program that was executed.
        program: String,
        /// Arguments passed to the program.
        args: Vec<String>,
        /// Why the command failed.
        reason: String,
    },
    /// The required compiler could not be used or installed.
    Toolchain {
        /// Version range the manifest asked for.
        requirement: String,
        /// Why the requirement could not be satisfied.
        reason: String,
    },
    /// No cache home could be determined for downloaded artifacts.
    CacheRoot,
    /// A library resolved to no input files.
    NoInputs {
        /// Directory the inputs were searched in.
        dir: PathBuf,
        /// Patterns that were searched.
        patterns: Vec<String>,
    },
    /// The generator property that carries dependency mounts is malformed.
    Mount {
        /// Why the property was rejected.
        reason: String,
    },
    /// A manifest plugin could not be resolved or verified.
    Plugin {
        /// Plugin key from `[plugins]`.
        name: String,
        /// Why resolution failed.
        reason: String,
    },
    /// A lockfile could not be read, written, or matched against `xidl.toml`.
    Lockfile {
        /// Lockfile path.
        path: PathBuf,
        /// Why the lockfile operation or check failed.
        reason: String,
    },
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Manifest(err) => write!(f, "{err}"),
            Self::ManifestNotFound { path } => write!(
                f,
                "no `{MANIFEST_FILE_NAME}` manifest found at {}",
                path.display()
            ),
            Self::Io { path, source } => write!(f, "failed to access {}: {source}", path.display()),
            Self::Source { name, src, reason } => {
                write!(
                    f,
                    "invalid source `{src}` for dependency `{name}`: {reason}"
                )
            }
            Self::Fetch { name, src, reason } => {
                write!(
                    f,
                    "failed to fetch dependency `{name}` from `{src}`: {reason}"
                )
            }
            Self::PathDependency { name, path, reason } => write!(
                f,
                "invalid path dependency `{name}` at {}: {reason}",
                path.display()
            ),
            Self::Command {
                program,
                args,
                reason,
            } => write!(f, "`{program} {}` failed: {reason}", args.join(" ")),
            Self::Toolchain {
                requirement,
                reason,
            } => write!(
                f,
                "the xidlc compiler does not satisfy `{requirement}` and could not be installed: {reason}"
            ),
            Self::CacheRoot => write!(
                f,
                "cannot locate the xidl cache: set XIDL_HOME or HOME so \
                 downloaded packages, toolchains, and plugins have a home"
            ),
            Self::Plugin { name, reason } => {
                write!(f, "failed to resolve plugin `{name}`: {reason}")
            }
            Self::Lockfile { path, reason } => {
                write!(f, "lockfile {}: {reason}", path.display())
            }
            Self::NoInputs { dir, patterns } => write!(
                f,
                "no IDL inputs found in {} for patterns [{}]",
                dir.display(),
                patterns.join(", ")
            ),
            Self::Mount { reason } => write!(f, "invalid dependency mounts: {reason}"),
        }
    }
}

impl Error for LibraryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Manifest(err) => Some(err),
            Self::Io { source, .. } => Some(source),
            Self::ManifestNotFound { .. }
            | Self::Source { .. }
            | Self::Fetch { .. }
            | Self::PathDependency { .. }
            | Self::Command { .. }
            | Self::Toolchain { .. }
            | Self::CacheRoot
            | Self::NoInputs { .. }
            | Self::Mount { .. }
            | Self::Plugin { .. }
            | Self::Lockfile { .. } => None,
        }
    }
}

impl LibraryError {
    /// IO failure that names `path`.
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// Plugin resolution failure that names `name`.
    pub(crate) fn plugin(name: &str, reason: impl Into<String>) -> Self {
        Self::Plugin {
            name: name.to_string(),
            reason: reason.into(),
        }
    }

    /// Lockfile failure that names `path`.
    pub(crate) fn lockfile(path: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        Self::Lockfile {
            path: path.into(),
            reason: reason.into(),
        }
    }
}

impl From<ManifestError> for LibraryError {
    fn from(err: ManifestError) -> Self {
        Self::Manifest(err)
    }
}
