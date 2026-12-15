//! External lint providers inspect a compilation and return findings, never artifacts.

use super::{RpcError, RpcRequest, RpcResponse};
use crate::jsonrpc::CompilationInput;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use xidl_parser::diagnostic::Severity;

/// One external rule finding, identified by the source unit in the compilation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintDiagnostic {
    /// Logical identity from `CompilationUnit.id`.
    pub unit_id: String,
    /// Plugin-defined rule identifier, independent of the compiler's rule set.
    pub code: String,
    /// Severity before the caller applies its warning policy.
    pub severity: Severity,
    /// Description of the finding.
    pub message: String,
    /// Half-open byte offsets in the unit source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Range<usize>>,
    /// Logical symbol to display when there is no source span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Plain text remediation supplied by the plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

/// Parameters of the `lint` request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintParams {
    /// All roots and their dependencies in compilation order.
    pub compilation: CompilationInput,
}

/// A compilation-scoped provider of external diagnostics.
pub trait Linter {
    /// Returns the semver requirement for the host compiler.
    fn get_engine_version(&self) -> Result<String, RpcError>;

    /// Inspects the requested projection of all selected units.
    fn lint(&self, compilation: CompilationInput) -> Result<Vec<LintDiagnostic>, RpcError>;
}

impl RpcRequest {
    pub(super) fn dispatch_lint(self, handler: &dyn Linter) -> RpcResponse {
        let outcome = match self.method.as_str() {
            "get_engine_version" => handler.get_engine_version().map(serde_json::Value::String),
            "lint" => serde_json::from_value::<LintParams>(self.params)
                .map_err(RpcError::from)
                .and_then(|params| handler.lint(params.compilation))
                .and_then(|diagnostics| Ok(serde_json::to_value(diagnostics)?)),
            other => Err(RpcError::method_not_found(other)),
        };
        RpcResponse::from_result(self.id, outcome)
    }
}
