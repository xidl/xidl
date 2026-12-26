#[cfg(feature = "cli")]
mod colors;
#[cfg(feature = "cli")]
mod miette_report;
mod report;
mod sarif;
mod span;
#[cfg(feature = "cli")]
mod theme;

#[cfg(feature = "cli")]
mod highlight;
#[cfg(feature = "cli")]
pub use highlight::TreeSitterMietteHighlighter;
#[cfg(feature = "cli")]
pub use miette_report::MietteDiagnostic;
pub use report::{
    DIAGNOSTIC_REPORT_SCHEMA_VERSION, DiagnosticRecord, DiagnosticReport, FILE_ERROR_CODE,
};
pub use sarif::{SARIF_SCHEMA_URI, SARIF_VERSION, SarifLog};

use self::span::SourcePosition;

use crate::error::{DiagnosticError, IdlcError, IdlcResult};
use crate::units::ImportError;
use std::ops::Range;
use xidl_parser::diagnostic::{Diagnostic, Severity};
use xidl_parser::error::ParseError;
use xidl_parser::parser::SyntaxPass;

/// Runner for IDL syntax diagnostics backed by [`SyntaxPass`].
pub struct DiagnosticRunner;

impl DiagnosticRunner {
    /// Creates a runner for IDL syntax diagnostics.
    pub fn new_idl() -> Self {
        Self
    }

    /// Runs the parser's [`SyntaxPass`] on `source`, returning structured diagnostics on error.
    pub fn run(&self, source: &str, filename: &str) -> IdlcResult<()> {
        let diagnostics = SyntaxPass::check_source(source)?;
        if diagnostics.is_empty() {
            return Ok(());
        }
        Err(self.from_diagnostics(source, filename, diagnostics))
    }

    /// Converts a parser failure, preserving structured diagnostics.
    pub fn from_parse_error(&self, source: &str, filename: &str, error: ParseError) -> IdlcError {
        match error {
            ParseError::Diagnostics(diagnostics) => {
                self.from_diagnostics(source, filename, diagnostics)
            }
            error => IdlcError::Parse(error),
        }
    }

    /// Converts an import failure, upgrading embedded syntax diagnostics into [`IdlcError::Diagnostics`].
    pub fn from_import_error(&self, error: ImportError) -> IdlcError {
        match error {
            ImportError::Diagnostics {
                path,
                source,
                diagnostics,
            } => self.from_diagnostics(&source, path.to_string_lossy().as_ref(), diagnostics),
            other => IdlcError::Import(other),
        }
    }

    /// Converts parser diagnostics into the compiler's structured diagnostic error.
    pub fn from_diagnostics(
        &self,
        source: &str,
        filename: &str,
        diagnostics: Vec<Diagnostic>,
    ) -> IdlcError {
        let errors = diagnostics
            .into_iter()
            .map(|diagnostic| {
                DiagnosticError::from_span(filename, source, diagnostic.span, diagnostic.message)
            })
            .collect();
        IdlcError::diagnostics(errors)
    }
}

/// Borrowed fields for rendering an external diagnostic without coupling to RPC transport types.
pub struct ExternalDiagnostic<'a> {
    /// External rule identifier.
    pub code: &'a str,
    /// Diagnostic severity.
    pub severity: Severity,
    /// Human-readable message describing the finding.
    pub message: &'a str,
    /// Optional half-open byte span in the unit source.
    pub span: Option<&'a Range<usize>>,
    /// Logical symbol location when no source span is present.
    pub location: Option<&'a str>,
    /// Optional remediation hint text.
    pub suggestion: Option<&'a str>,
}

/// Formats compiler and external lint findings using one source location convention.
pub struct DiagnosticDisplay<'a> {
    filename: &'a str,
    source: &'a str,
    offset: Option<usize>,
    location: Option<&'a str>,
    severity: Severity,
    code: &'a str,
    message: &'a str,
    suggestion: Option<Suggestion<'a>>,
}

enum Suggestion<'a> {
    Annotation(&'a str),
    Help(&'a str),
}

impl<'a> DiagnosticDisplay<'a> {
    /// Creates a display formatter for one compiler diagnostic.
    pub fn new(filename: &'a str, source: &'a str, diagnostic: &'a Diagnostic) -> Self {
        Self {
            filename,
            source,
            offset: diagnostic
                .has_span()
                .then_some(diagnostic.span.start.min(source.len())),
            location: diagnostic.location.as_deref(),
            severity: diagnostic.severity,
            code: diagnostic.code.as_str(),
            message: &diagnostic.message,
            suggestion: diagnostic.suggestion.as_deref().map(Suggestion::Annotation),
        }
    }

    /// Creates a display formatter for an external diagnostic with a provider-defined rule ID.
    pub fn from_external(
        filename: &'a str,
        source: &'a str,
        diagnostic: ExternalDiagnostic<'a>,
    ) -> Self {
        Self {
            filename,
            source,
            offset: diagnostic
                .span
                .filter(|span| !span.is_empty() && source.get((*span).clone()).is_some())
                .map(|span| span.start),
            location: diagnostic.location,
            severity: diagnostic.severity,
            code: diagnostic.code,
            message: diagnostic.message,
            suggestion: diagnostic.suggestion.map(Suggestion::Help),
        }
    }

    /// Prints this diagnostic to stderr with source or symbol location and suggestion.
    pub fn print(&self) {
        eprintln!("{self}");
    }
}

impl std::fmt::Display for DiagnosticDisplay<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{}", self.filename)?;
        if let Some(position) = self
            .offset
            .and_then(|offset| SourcePosition::from_offset(self.source, offset))
        {
            write!(f, ":{}:{}", position.line, position.column)?;
        } else if let Some(location) = self.location.filter(|loc| !loc.is_empty()) {
            write!(f, " ({location})")?;
        }
        write!(f, ": {severity}[{}]: {}", self.code, self.message)?;
        match self.suggestion {
            Some(Suggestion::Annotation(name)) => write!(f, "\n  did you mean `@{name}`?"),
            Some(Suggestion::Help(message)) => write!(f, "\n  help: {message}"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
