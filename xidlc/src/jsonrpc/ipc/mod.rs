//! Types and a small synchronous RPC contract for xidlc codegen and lint plugins.
//!
//! This replaces the former generated JSON-RPC scaffolding. The wire protocol
//! is newline-delimited JSON, strictly request/response (one in flight):
//!
//! ```text
//! → {"id":1,"method":"get_engine_version"}
//! ← {"id":1,"result":"*"}
//! → {"id":2,"method":"get_properties"}
//! ← {"id":2,"result":{...}}
//! → {"id":3,"method":"generate","params":{"input":{...},"path":"a.idl","props":{...}}}
//! ← {"id":3,"result":[...]}
//! ← {"id":3,"error":{"message":"..."}}
//! ```
//!
//! External plugins speak this protocol on stdio (`xidl-<lang>` child process).
//! Built-in generators implement [`Codegen`] and are called directly in-process.

mod lint;
mod utils;

pub use lint::{LintDiagnostic, LintParams, Linter};
pub use utils::{serve_linter_stdio, serve_linter_stdio_dyn, serve_stdio, serve_stdio_dyn};

use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use xidl_parser::hir::ParserProperties;

/// Error carried across the plugin boundary.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RpcError {
    /// Human-readable error message returned by a plugin or framing layer.
    pub message: String,
}

impl RpcError {
    /// Creates an RPC error with `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Creates an error for an unrecognized RPC method name.
    pub fn method_not_found(method: &str) -> Self {
        Self::new(format!("method not found: {method}"))
    }

    /// Creates an error for malformed or mismatched RPC parameters.
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(format!("invalid params: {}", message.into()))
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RpcError {}

impl From<serde_json::Error> for RpcError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(err.to_string())
    }
}

impl From<std::io::Error> for RpcError {
    fn from(err: std::io::Error) -> Self {
        Self::new(err.to_string())
    }
}

/// External codegen plugin contract spoken over the NDJSON stdio protocol.
pub trait Codegen {
    /// Returns the semver requirement for the host `xidlc` version.
    fn get_engine_version(&self) -> Result<String, RpcError>;
    /// Returns parser and pipeline properties requested by this plugin.
    fn get_properties(&self) -> Result<ParserProperties, RpcError>;
    /// Generates file or intermediate artifacts for `input`.
    fn generate(
        &self,
        input: CodegenInput,
        path: String,
        props: ParserProperties,
    ) -> Result<Vec<Artifact>, RpcError>;
}

/// Intermediate RPC HIR artifact forwarded to another target stage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactHir {
    /// Target language name that will consume this HIR.
    pub lang: String,
    /// Lowered language-neutral specification.
    pub hir: xidl_parser::hir::Specification,
    /// Stage properties attached to the forwarded HIR.
    pub props: ParserProperties,
}

/// Intermediate REST HIR artifact forwarded to an HTTP target stage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactRestHir {
    /// Target language name that will consume this REST HIR.
    pub lang: String,
    /// Projected REST HIR document.
    pub rest_hir: xidl_parser::rest_hir::RestHirDocument,
    /// Stage properties attached to the forwarded REST HIR.
    pub props: ParserProperties,
}

/// Intermediate JSON-RPC HIR artifact forwarded to a JSON-RPC target stage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactJsonRpcHir {
    /// Target language name that will consume this JSON-RPC HIR.
    pub lang: String,
    /// Projected JSON-RPC HIR document.
    pub jsonrpc_hir: xidl_parser::jsonrpc_hir::JsonRpcHirDocument,
    /// Stage properties attached to the forwarded JSON-RPC HIR.
    pub props: ParserProperties,
}

/// Generated output file artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactFile {
    /// Relative output path of the generated file.
    pub path: String,
    /// Rendered file contents.
    pub content: String,
}

/// Discriminant identifying the active [`Artifact`] payload variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactKind {
    /// Lowered RPC HIR payload.
    Hir,
    /// Projected REST HIR payload.
    RestHir,
    /// Projected JSON-RPC HIR payload.
    JsonRpcHir,
    /// Rendered output file payload.
    File,
}

/// Intermediate pipeline payload. Stages either emit files or hand the next
/// semantic layer back to the driver.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum Artifact {
    /// Forwarded RPC HIR artifact.
    Hir(ArtifactHir),
    /// Forwarded REST HIR artifact.
    RestHir(ArtifactRestHir),
    /// Forwarded JSON-RPC HIR artifact.
    JsonRpcHir(ArtifactJsonRpcHir),
    /// Emitted output file artifact.
    File(ArtifactFile),
}

impl Artifact {
    /// Wraps an [`ArtifactHir`] payload.
    pub fn new_hir(value: ArtifactHir) -> Self {
        Self::Hir(value)
    }

    /// Wraps an [`ArtifactRestHir`] payload.
    pub fn new_rest_hir(value: ArtifactRestHir) -> Self {
        Self::RestHir(value)
    }

    /// Wraps an [`ArtifactJsonRpcHir`] payload.
    pub fn new_jsonrpc_hir(value: ArtifactJsonRpcHir) -> Self {
        Self::JsonRpcHir(value)
    }

    /// Wraps an [`ArtifactFile`] payload.
    pub fn new_file(value: ArtifactFile) -> Self {
        Self::File(value)
    }

    /// Returns the discriminant tag of this artifact.
    pub fn tag(&self) -> ArtifactKind {
        match self {
            Self::Hir(_) => ArtifactKind::Hir,
            Self::RestHir(_) => ArtifactKind::RestHir,
            Self::JsonRpcHir(_) => ArtifactKind::JsonRpcHir,
            Self::File(_) => ArtifactKind::File,
        }
    }

    /// Returns `true` when this artifact holds an RPC HIR payload.
    pub fn is_hir(&self) -> bool {
        matches!(self, Self::Hir(_))
    }

    /// Returns `true` when this artifact holds a REST HIR payload.
    pub fn is_rest_hir(&self) -> bool {
        matches!(self, Self::RestHir(_))
    }

    /// Returns `true` when this artifact holds a JSON-RPC HIR payload.
    pub fn is_jsonrpc_hir(&self) -> bool {
        matches!(self, Self::JsonRpcHir(_))
    }

    /// Returns `true` when this artifact holds an emitted file.
    pub fn is_file(&self) -> bool {
        matches!(self, Self::File(_))
    }

    /// Borrows the `Hir` payload or returns a typed [`RpcError`].
    pub fn try_as_hir(&self) -> Result<&ArtifactHir, RpcError> {
        match self {
            Self::Hir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected Hir artifact, got {:?}",
                other.tag()
            ))),
        }
    }

    /// Borrows the `RestHir` payload or returns a typed [`RpcError`].
    pub fn try_as_rest_hir(&self) -> Result<&ArtifactRestHir, RpcError> {
        match self {
            Self::RestHir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected RestHir artifact, got {:?}",
                other.tag()
            ))),
        }
    }

    /// Borrows the `JsonRpcHir` payload or returns a typed [`RpcError`].
    pub fn try_as_jsonrpc_hir(&self) -> Result<&ArtifactJsonRpcHir, RpcError> {
        match self {
            Self::JsonRpcHir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected JsonRpcHir artifact, got {:?}",
                other.tag()
            ))),
        }
    }

    /// Borrows the `File` payload or returns a typed [`RpcError`].
    pub fn try_as_file(&self) -> Result<&ArtifactFile, RpcError> {
        match self {
            Self::File(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected File artifact, got {:?}",
                other.tag()
            ))),
        }
    }

    /// Consumes this artifact as `Hir` or returns a typed [`RpcError`].
    pub fn try_into_hir(self) -> Result<ArtifactHir, RpcError> {
        match self {
            Self::Hir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected Hir artifact, got {:?}",
                other.tag()
            ))),
        }
    }

    /// Consumes this artifact as `RestHir` or returns a typed [`RpcError`].
    pub fn try_into_rest_hir(self) -> Result<ArtifactRestHir, RpcError> {
        match self {
            Self::RestHir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected RestHir artifact, got {:?}",
                other.tag()
            ))),
        }
    }

    /// Consumes this artifact as `JsonRpcHir` or returns a typed [`RpcError`].
    pub fn try_into_jsonrpc_hir(self) -> Result<ArtifactJsonRpcHir, RpcError> {
        match self {
            Self::JsonRpcHir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected JsonRpcHir artifact, got {:?}",
                other.tag()
            ))),
        }
    }

    /// Consumes this artifact as `File` or returns a typed [`RpcError`].
    pub fn try_into_file(self) -> Result<ArtifactFile, RpcError> {
        match self {
            Self::File(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected File artifact, got {:?}",
                other.tag()
            ))),
        }
    }
}

/// Semantic input handed to a generator stage.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum CodegenInput {
    /// Language-neutral lowered HIR specification.
    RpcHir(xidl_parser::hir::Specification),
    /// Projected REST HTTP HIR document.
    RestHir(xidl_parser::rest_hir::RestHirDocument),
    /// Projected JSON-RPC HIR document.
    JsonRpcHir(xidl_parser::jsonrpc_hir::JsonRpcHirDocument),
    /// Compilation inputs for a generator advertising `generation_scope = "compilation"`.
    Compilation(Box<super::CompilationInput>),
}

impl CodegenInput {
    /// Creates an [`Self::RpcHir`] input.
    pub fn new_rpc_hir(value: xidl_parser::hir::Specification) -> Self {
        Self::RpcHir(value)
    }

    /// Creates a [`Self::RestHir`] input.
    pub fn new_rest_hir(value: xidl_parser::rest_hir::RestHirDocument) -> Self {
        Self::RestHir(value)
    }

    /// Creates a [`Self::JsonRpcHir`] input.
    pub fn new_jsonrpc_hir(value: xidl_parser::jsonrpc_hir::JsonRpcHirDocument) -> Self {
        Self::JsonRpcHir(value)
    }

    /// Creates a [`Self::Compilation`] input.
    pub fn new_compilation(value: super::CompilationInput) -> Self {
        Self::Compilation(Box::new(value))
    }

    /// Returns `true` when this input is an RPC HIR specification.
    pub fn is_rpc_hir(&self) -> bool {
        matches!(self, Self::RpcHir(_))
    }

    /// Returns `true` when this input is a REST HIR document.
    pub fn is_rest_hir(&self) -> bool {
        matches!(self, Self::RestHir(_))
    }

    /// Returns `true` when this input is a JSON-RPC HIR document.
    pub fn is_jsonrpc_hir(&self) -> bool {
        matches!(self, Self::JsonRpcHir(_))
    }

    /// Returns `true` when this input is a whole-compilation payload.
    pub fn is_compilation(&self) -> bool {
        matches!(self, Self::Compilation(_))
    }

    /// Returns the kind label of this input variant.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::RpcHir(_) => "RpcHir",
            Self::RestHir(_) => "RestHir",
            Self::JsonRpcHir(_) => "JsonRpcHir",
            Self::Compilation(_) => "Compilation",
        }
    }

    /// Consumes this input as `RpcHir` or returns a typed [`RpcError`].
    pub fn try_into_rpc_hir(self) -> Result<xidl_parser::hir::Specification, RpcError> {
        match self {
            Self::RpcHir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected RpcHir input, got {}",
                other.kind_name()
            ))),
        }
    }

    /// Consumes this input as `RestHir` or returns a typed [`RpcError`].
    pub fn try_into_rest_hir(self) -> Result<xidl_parser::rest_hir::RestHirDocument, RpcError> {
        match self {
            Self::RestHir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected RestHir input, got {}",
                other.kind_name()
            ))),
        }
    }

    /// Consumes this input as `JsonRpcHir` or returns a typed [`RpcError`].
    pub fn try_into_jsonrpc_hir(
        self,
    ) -> Result<xidl_parser::jsonrpc_hir::JsonRpcHirDocument, RpcError> {
        match self {
            Self::JsonRpcHir(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected JsonRpcHir input, got {}",
                other.kind_name()
            ))),
        }
    }

    /// Consumes this input as `Compilation` or returns a typed [`RpcError`].
    pub fn try_into_compilation(self) -> Result<Box<super::CompilationInput>, RpcError> {
        match self {
            Self::Compilation(value) => Ok(value),
            other => Err(RpcError::invalid_params(format!(
                "xidlc ipc: expected Compilation input, got {}",
                other.kind_name()
            ))),
        }
    }
}

/// `generate` request payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateParams {
    /// Typed semantic input for the generator stage.
    pub input: CodegenInput,
    /// Logical input path for the unit being generated.
    pub path: String,
    /// Merged compiler and target properties.
    pub props: ParserProperties,
}

/// Wire request. `params` is a JSON object (or null for no-arg methods).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    /// Monotonic request identifier echoed in [`RpcResponse::id`].
    pub id: u64,
    /// RPC method name (`get_engine_version`, `get_properties`, `generate`, `lint`).
    pub method: String,
    /// Optional JSON parameters object for `method`.
    #[serde(default)]
    pub params: serde_json::Value,
}

/// Wire response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    /// Request identifier echoed from [`RpcRequest::id`].
    pub id: u64,
    /// Serialized success result, present when `error` is `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    /// Serialized RPC failure, present when `result` is `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

fn dispatch(handler: &dyn Codegen, request: RpcRequest) -> RpcResponse {
    let outcome = match request.method.as_str() {
        "get_engine_version" => handler
            .get_engine_version()
            .and_then(|value| Ok(serde_json::to_value(value)?)),
        "get_properties" => handler
            .get_properties()
            .and_then(|value| Ok(serde_json::to_value(value)?)),
        "generate" => serde_json::from_value::<GenerateParams>(request.params)
            .map_err(RpcError::from)
            .and_then(|params| {
                handler
                    .generate(params.input, params.path, params.props)
                    .and_then(|value| Ok(serde_json::to_value(value)?))
            }),
        other => Err(RpcError::method_not_found(other)),
    };
    RpcResponse::from_result(request.id, outcome)
}

impl RpcResponse {
    fn from_result(id: u64, outcome: Result<serde_json::Value, RpcError>) -> Self {
        match outcome {
            Ok(result) => Self {
                id,
                result: Some(result),
                error: None,
            },
            Err(error) => Self {
                id,
                result: None,
                error: Some(error),
            },
        }
    }
}

/// Client half of the NDJSON protocol, talking to an external plugin child
/// process over its stdio pipes.
pub struct PluginClient {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    stdout: std::io::BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl PluginClient {
    pub(crate) fn get_engine_version(&mut self) -> Result<String, RpcError> {
        self.call("get_engine_version", serde_json::Value::Null)
    }

    /// Spawns external plugin executable `exe` connected over piped stdio.
    pub fn spawn(exe: &str) -> Result<Self, RpcError> {
        use std::process::Stdio;
        let mut child = std::process::Command::new(exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        Ok(Self {
            child,
            stdin,
            stdout: std::io::BufReader::new(
                stdout.ok_or_else(|| RpcError::new("plugin process has no piped stdout"))?,
            ),
            next_id: 1,
        })
    }

    /// Invokes RPC `method` with `params` and decodes the response payload.
    pub fn call<T>(&mut self, method: &str, params: serde_json::Value) -> Result<T, RpcError>
    where
        T: serde::de::DeserializeOwned,
    {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let request = serde_json::json!({
            "id": id,
            "method": method,
            "params": params,
        });
        {
            let stdin = self
                .stdin
                .as_mut()
                .ok_or_else(|| RpcError::new("plugin stdin already closed"))?;
            writeln!(stdin, "{}", serde_json::to_string(&request)?)?;
            stdin.flush()?;
        }

        let mut line = String::new();
        let read = self.stdout.read_line(&mut line)?;
        if read == 0 {
            return Err(RpcError::new("plugin closed the response stream"));
        }
        let response: RpcResponse = serde_json::from_str(line.trim())?;
        if response.id != id {
            return Err(RpcError::new(format!(
                "plugin response id mismatch: expected {id}, got {}",
                response.id
            )));
        }
        if let Some(error) = response.error {
            return Err(error);
        }
        let value = response.result.unwrap_or(serde_json::Value::Null);
        Ok(serde_json::from_value(value)?)
    }

    /// Close stdin and wait for the plugin to exit.
    pub fn shutdown(&mut self) {
        self.stdin.take();
        let _ = self.child.wait();
    }
}

impl Drop for PluginClient {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests;
