//! Miette diagnostic rendering adapter for CLI output.

use crate::error::DiagnosticError;
use miette::{Diagnostic, LabeledSpan, NamedSource, Report, SourceCode, SourceSpan};
use std::error::Error;
use std::fmt;

/// CLI-only `miette::Diagnostic` adapter wrapping a feature-independent [`DiagnosticError`].
#[derive(Debug)]
pub struct MietteDiagnostic {
    message: String,
    label: String,
    source: NamedSource<String>,
    span: SourceSpan,
}

impl MietteDiagnostic {
    /// Converts this diagnostic adapter into a printable `miette::Report`.
    pub fn into_report(self) -> Report {
        Report::new(self)
    }
}

impl From<DiagnosticError> for MietteDiagnostic {
    fn from(error: DiagnosticError) -> Self {
        let source = NamedSource::new(error.filename, error.src).with_language("idl");
        let span: SourceSpan = (error.offset, error.len).into();
        Self {
            message: error.message,
            label: error.label,
            source,
            span,
        }
    }
}

impl fmt::Display for MietteDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for MietteDiagnostic {}

impl Diagnostic for MietteDiagnostic {
    fn source_code(&self) -> Option<&dyn SourceCode> {
        Some(&self.source)
    }

    fn labels(&self) -> Option<Box<dyn Iterator<Item = LabeledSpan> + '_>> {
        Some(Box::new(std::iter::once(LabeledSpan::at(
            self.span,
            self.label.clone(),
        ))))
    }
}
