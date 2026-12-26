//! Machine-readable lint diagnostic records and JSON schema v1 reports.

use super::ExternalDiagnostic;
use super::sarif::SarifLog;
use super::span::SourceRegion;
use crate::error::{IdlcError, IdlcResult};
use serde::Serialize;
use xidl_parser::diagnostic::{Diagnostic, Severity};

/// Schema version emitted by [`DiagnosticReport`].
pub const DIAGNOSTIC_REPORT_SCHEMA_VERSION: u32 = 1;

/// Rule code assigned to file-level errors in structured lint reports.
pub const FILE_ERROR_CODE: &str = "file_error";

/// One structured lint diagnostic ready for JSON or SARIF serialization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagnosticRecord {
    /// Source file path or unit identifier associated with this diagnostic.
    pub file: String,
    /// Severity level serialized as `"error"` or `"warning"`.
    pub severity: Severity,
    /// Stable rule identifier or `"file_error"` for file-level errors.
    pub code: String,
    /// Human-readable description of the diagnostic.
    pub message: String,
    /// 1-based starting line number when a valid source span exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// 1-based UTF-8 starting column number when a valid source span exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    /// 1-based ending line number when a valid source span exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_line: Option<usize>,
    /// 1-based UTF-8 exclusive ending column number when a valid source span exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_column: Option<usize>,
    /// Logical symbol location when supplied by a diagnostic pass or plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Optional remediation or spelling suggestion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

impl DiagnosticRecord {
    /// Builds a structured record from a built-in compiler [`Diagnostic`].
    pub fn from_compiler(filename: &str, source: &str, diagnostic: &Diagnostic) -> Self {
        let region = SourceRegion::from_span(source, &diagnostic.span);
        Self::from_parts(
            filename,
            diagnostic.severity,
            diagnostic.code.as_str(),
            &diagnostic.message,
        )
        .with_region(region)
        .with_location(diagnostic.location.as_deref())
        .with_suggestion(diagnostic.suggestion.as_deref())
    }

    /// Builds a structured record from an [`ExternalDiagnostic`] emitted by a plugin.
    pub fn from_external(filename: &str, source: &str, diagnostic: ExternalDiagnostic<'_>) -> Self {
        let region = diagnostic
            .span
            .and_then(|span| SourceRegion::from_span(source, span));
        Self::from_parts(
            filename,
            diagnostic.severity,
            diagnostic.code,
            diagnostic.message,
        )
        .with_region(region)
        .with_location(diagnostic.location)
        .with_suggestion(diagnostic.suggestion)
    }

    /// Builds a structured error record for a file-level read, parse, or import failure.
    pub fn from_file_error(filename: &str, message: impl Into<String>) -> Self {
        Self {
            file: filename.to_owned(),
            severity: Severity::Error,
            code: FILE_ERROR_CODE.to_owned(),
            message: message.into(),
            line: None,
            column: None,
            end_line: None,
            end_column: None,
            location: None,
            suggestion: None,
        }
    }

    fn from_parts(filename: &str, severity: Severity, code: &str, message: &str) -> Self {
        Self {
            file: filename.to_owned(),
            severity,
            code: code.to_owned(),
            message: message.to_owned(),
            line: None,
            column: None,
            end_line: None,
            end_column: None,
            location: None,
            suggestion: None,
        }
    }

    fn with_region(mut self, region: Option<SourceRegion>) -> Self {
        if let Some(region) = region {
            self.line = Some(region.line);
            self.column = Some(region.column);
            self.end_line = Some(region.end_line);
            self.end_column = Some(region.end_column);
        }
        self
    }

    fn with_location(mut self, location: Option<&str>) -> Self {
        self.location = location.filter(|loc| !loc.is_empty()).map(str::to_owned);
        self
    }

    fn with_suggestion(mut self, suggestion: Option<&str>) -> Self {
        self.suggestion = suggestion
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        self
    }
}

/// Deterministic machine-readable lint report (`schema_version = 1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagnosticReport {
    /// Version of the JSON diagnostic report schema.
    pub schema_version: u32,
    /// Diagnostics collected in execution order.
    pub diagnostics: Vec<DiagnosticRecord>,
}

impl Default for DiagnosticReport {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticReport {
    /// Creates an empty version-1 diagnostic report.
    pub fn new() -> Self {
        Self {
            schema_version: DIAGNOSTIC_REPORT_SCHEMA_VERSION,
            diagnostics: Vec::new(),
        }
    }

    /// Appends one diagnostic record to this report.
    pub fn push(&mut self, record: DiagnosticRecord) {
        self.diagnostics.push(record);
    }

    /// Renders this report as deterministic pretty-printed JSON.
    pub fn to_json_pretty(&self) -> IdlcResult<String> {
        serde_json::to_string_pretty(self).map_err(IdlcError::from)
    }

    /// Converts this report into a SARIF 2.1.0 log document.
    pub fn to_sarif(&self) -> SarifLog {
        SarifLog::from_report(self)
    }

    /// Renders this report as pretty-printed SARIF 2.1.0 JSON.
    pub fn to_sarif_pretty(&self) -> IdlcResult<String> {
        self.to_sarif().to_json_pretty()
    }
}
