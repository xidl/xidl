//! Bundle backend that runs the `xidlc` compiler in-process.

use crate::error::Error;
use crate::spec::{DocumentOption, GenerateSpec};
use xidlc::error::{DiagnosticError, DiagnosticListError, IdlcError};

/// Runs generation by linking the `xidlc` compiler driver into this process.
pub(crate) struct BundleBackend;

impl BundleBackend {
    /// Executes the compiler driver for the request and maps errors.
    pub(crate) fn run(&self, spec: &GenerateSpec) -> Result<(), Error> {
        spec.validate()?;
        let mut props = std::collections::HashMap::new();
        let openapi_version = match &spec.document {
            Some(DocumentOption::OpenApiVersion(version)) => Some(version.clone()),
            Some(DocumentOption::JsonSchemaId(template)) => {
                props.insert(
                    xidlc::driver::JSON_SCHEMA_ID_PROPERTY.into(),
                    template.clone().into(),
                );
                None
            }
            None => None,
        };
        let args = xidlc::driver::ArgsGenerate {
            lang: spec.lang.clone(),
            out_dir: spec.out_dir.to_string_lossy().into_owned(),
            client: spec.client,
            server: spec.server,
            mock: spec.mock,
            dry_run: false,
            api_version: spec.api_version.clone(),
            api_versions: spec.api_versions.clone(),
            openapi_version,
            files: spec.inputs.clone(),
        };
        xidlc::driver::Driver::run_with_props(args, props).map_err(Self::map_error)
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
