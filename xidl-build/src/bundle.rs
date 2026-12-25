//! Bundle backend that runs the `xidlc` compiler in-process.

use crate::error::Error;
use crate::spec::GenerateSpec;
use xidlc::error::{DiagnosticError, DiagnosticListError, IdlcError};

/// Runs generation by linking the `xidlc` compiler driver into this process.
pub(crate) struct BundleBackend;

impl BundleBackend {
    /// Executes the compiler driver for the request and maps errors.
    pub(crate) fn run(&self, spec: &GenerateSpec) -> Result<(), Error> {
        spec.validate()?;
        let base_args = xidlc::driver::ArgsGenerate::new(
            spec.canonical_lang(),
            spec.out_dir.to_string_lossy().into_owned(),
            spec.inputs.clone(),
        )
        .with_client(spec.client)
        .with_server(spec.server)
        .with_mock(spec.mock)
        .with_dry_run(false)
        .with_api_version(spec.api_version.clone())
        .with_api_versions(spec.api_versions.clone());
        let args = spec
            .target_options
            .iter()
            .fold(base_args, |args, (key, value)| {
                args.with_target_option(key.clone(), value.clone())
            });
        xidlc::driver::Driver::run(args).map_err(Self::map_error)
    }

    /// Preserves IO failures and flattens compiler failures into messages.
    fn map_error(err: IdlcError) -> Error {
        match err {
            IdlcError::Io(io_err) => Error::Io(io_err),
            IdlcError::Diagnostics(DiagnosticListError { diagnostics }) => {
                Error::Compile(Self::format_diagnostics(&diagnostics))
            }
            other => Error::Compile(other.to_string()),
        }
    }

    /// Formats compiler diagnostics as `filename: message (label)` lines.
    fn format_diagnostics(diagnostics: &[DiagnosticError]) -> String {
        diagnostics
            .iter()
            .map(|diagnostic| {
                format!(
                    "{}: {} ({})",
                    diagnostic.filename, diagnostic.message, diagnostic.label
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
