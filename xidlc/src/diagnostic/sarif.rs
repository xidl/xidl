//! SARIF 2.1.0 serialization for structured lint diagnostic reports.

use super::report::{DiagnosticRecord, DiagnosticReport};
use crate::error::{IdlcError, IdlcResult};
use serde::Serialize;
use std::collections::HashSet;
use xidl_parser::diagnostic::Severity;

/// Official JSON schema URI for SARIF 2.1.0 documents.
pub const SARIF_SCHEMA_URI: &str = "https://json.schemastore.org/sarif-2.1.0.json";

/// SARIF specification version emitted by `xidlc`.
pub const SARIF_VERSION: &str = "2.1.0";

const TOOL_NAME: &str = "xidlc";
const TOOL_INFORMATION_URI: &str = "https://github.com/xidl/xidl";

/// Top-level SARIF 2.1.0 log document produced from a [`DiagnosticReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SarifLog {
    #[serde(rename = "$schema")]
    schema: &'static str,
    version: &'static str,
    runs: Vec<SarifRun>,
}

impl SarifLog {
    /// Builds a SARIF 2.1.0 log with deduplicated rules from `report`.
    pub fn from_report(report: &DiagnosticReport) -> Self {
        let mut seen_rules = HashSet::new();
        let mut rules = Vec::new();
        let mut results = Vec::with_capacity(report.diagnostics.len());

        for record in &report.diagnostics {
            if seen_rules.insert(record.code.as_str()) {
                rules.push(SarifRule {
                    id: record.code.clone(),
                });
            }
            results.push(SarifResult::from_record(record));
        }

        Self {
            schema: SARIF_SCHEMA_URI,
            version: SARIF_VERSION,
            runs: vec![SarifRun {
                tool: SarifTool {
                    driver: SarifDriver {
                        name: TOOL_NAME,
                        version: env!("CARGO_PKG_VERSION"),
                        information_uri: TOOL_INFORMATION_URI,
                        rules,
                    },
                },
                results,
            }],
        }
    }

    /// Serializes this SARIF 2.1.0 log as deterministic pretty-printed JSON.
    pub fn to_json_pretty(&self) -> IdlcResult<String> {
        serde_json::to_string_pretty(self).map_err(IdlcError::from)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct SarifRun {
    tool: SarifTool,
    results: Vec<SarifResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct SarifTool {
    driver: SarifDriver,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifDriver {
    name: &'static str,
    version: &'static str,
    information_uri: &'static str,
    rules: Vec<SarifRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct SarifRule {
    id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifResult {
    rule_id: String,
    level: &'static str,
    message: SarifMessage,
    locations: Vec<SarifLocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    properties: Option<SarifResultProperties>,
}

impl SarifResult {
    fn from_record(record: &DiagnosticRecord) -> Self {
        let level = match record.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let properties = record
            .suggestion
            .as_ref()
            .map(|suggestion| SarifResultProperties {
                suggestion: suggestion.clone(),
            });
        Self {
            rule_id: record.code.clone(),
            level,
            message: SarifMessage {
                text: record.message.clone(),
            },
            locations: vec![SarifLocation::from_record(record)],
            properties,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct SarifMessage {
    text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct SarifResultProperties {
    suggestion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifLocation {
    physical_location: SarifPhysicalLocation,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    logical_locations: Vec<SarifLogicalLocation>,
}

impl SarifLocation {
    fn from_record(record: &DiagnosticRecord) -> Self {
        let region = match (
            record.line,
            record.column,
            record.end_line,
            record.end_column,
        ) {
            (Some(start_line), Some(start_column), Some(end_line), Some(end_column)) => {
                Some(SarifRegion {
                    start_line,
                    start_column,
                    end_line,
                    end_column,
                })
            }
            _ => None,
        };
        let logical_locations = record
            .location
            .as_deref()
            .map(SarifLogicalLocation::from_qualified_name)
            .into_iter()
            .collect();
        Self {
            physical_location: SarifPhysicalLocation {
                artifact_location: SarifArtifactLocation {
                    uri: record.file.replace('\\', "/"),
                },
                region,
            },
            logical_locations,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifPhysicalLocation {
    artifact_location: SarifArtifactLocation,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<SarifRegion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct SarifArtifactLocation {
    uri: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifRegion {
    start_line: usize,
    start_column: usize,
    end_line: usize,
    end_column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SarifLogicalLocation {
    name: String,
    fully_qualified_name: String,
}

impl SarifLogicalLocation {
    fn from_qualified_name(location: &str) -> Self {
        let name = location
            .rsplit("::")
            .next()
            .filter(|segment| !segment.is_empty())
            .unwrap_or(location);
        Self {
            name: name.to_owned(),
            fully_qualified_name: location.to_owned(),
        }
    }
}
