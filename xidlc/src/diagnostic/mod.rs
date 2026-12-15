#[cfg(feature = "cli")]
mod colors;
#[cfg(feature = "cli")]
mod theme;

#[cfg(feature = "cli")]
mod highlight;
#[cfg(feature = "cli")]
pub use highlight::TreeSitterMietteHighlighter;

use crate::error::{DiagnosticError, IdlcError, IdlcResult};
use crate::jsonrpc::LintDiagnostic;
use xidl_parser::diagnostic::{Diagnostic, Severity, SyntaxPass};
use xidl_parser::error::ParseError;

/// Runner for IDL syntax diagnostics backed by [`SyntaxPass`].
pub struct DiagnosticRunner;

impl DiagnosticRunner {
    /// Creates a runner for IDL syntax diagnostics.
    pub fn new_idl() -> Self {
        Self
    }

    /// Runs the parser's [`SyntaxPass`] on `source`, returning miette-ready diagnostics on error.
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

    /// Converts parser diagnostics into the compiler's miette-ready error.
    pub fn from_diagnostics(
        &self,
        source: &str,
        filename: &str,
        diagnostics: Vec<Diagnostic>,
    ) -> IdlcError {
        let errors = diagnostics
            .into_iter()
            .map(|diagnostic| {
                let offset = diagnostic.span.start;
                let len = diagnostic.span.end.saturating_sub(offset);
                DiagnosticError::from_span(filename, source, offset, len, diagnostic.message)
            })
            .collect();
        IdlcError::diagnostics(errors)
    }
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

    /// Creates a display formatter for an external diagnostic with a plugin-defined rule ID.
    pub fn from_lint(filename: &'a str, source: &'a str, diagnostic: &'a LintDiagnostic) -> Self {
        Self {
            filename,
            source,
            offset: diagnostic
                .span
                .as_ref()
                .filter(|span| !span.is_empty() && source.get((*span).clone()).is_some())
                .map(|span| span.start),
            location: diagnostic.location.as_deref(),
            severity: diagnostic.severity,
            code: &diagnostic.code,
            message: &diagnostic.message,
            suggestion: diagnostic.suggestion.as_deref().map(Suggestion::Help),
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
        if let Some(prefix) = self.offset.and_then(|offset| self.source.get(..offset)) {
            let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
            let column = prefix
                .rsplit('\n')
                .next()
                .map_or(1, |line| line.chars().count() + 1);
            write!(f, ":{line}:{column}")?;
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
