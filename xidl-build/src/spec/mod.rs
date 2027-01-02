//! Generation request shared by the CLI and bundled compiler backends.

#[cfg(test)]
mod tests;

use crate::error::Error;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Target option key selecting the OpenAPI document version.
pub(crate) const OPENAPI_VERSION_OPTION: &str = "openapi_version";

/// Canonical generator languages that accept `--client`, `--server`, and
/// `--mock` switches.
pub(crate) const CLIENT_SERVER_LANGS: [&str; 9] = [
    "rust",
    "rust-jsonrpc",
    "rust-axum",
    "typescript",
    "typescript-jsonrpc",
    "typescript-rest",
    "go",
    "go-rest",
    "go-jsonrpc",
];

/// The generation request assembled by [`Builder`](crate::Builder) and executed
/// by one backend.
pub(crate) struct GenerateSpec {
    pub(crate) lang: String,
    pub(crate) out_dir: PathBuf,
    pub(crate) client: bool,
    pub(crate) server: bool,
    pub(crate) mock: bool,
    pub(crate) api_version: Option<String>,
    pub(crate) api_versions: Option<String>,
    pub(crate) target_options: BTreeMap<String, String>,
    pub(crate) inputs: Vec<PathBuf>,
}

impl GenerateSpec {
    /// Resolves built-in generator names and aliases to their canonical names,
    /// matching `xidlc::targets::Plugin::canonical_name`.
    pub(crate) fn canonicalize_lang(name: &str) -> &str {
        match name {
            "hir" => "hir",
            "rest_hir" | "rest-hir" => "rest-hir",
            "jsonrpc_hir" | "jsonrpc-hir" => "jsonrpc-hir",
            "typed_ast" | "typed-ast" => "typed-ast",
            "rs" | "rust" => "rust",
            "rust_jsonrpc" | "rust-jsonrpc" | "rs_jsonrpc" | "rs-jsonrpc" => "rust-jsonrpc",
            "axum" | "rust_axum" | "rust-axum" | "rs_axum" | "rs-axum" => "rust-axum",
            "ts" | "typescript" => "typescript",
            "ts_jsonrpc" | "ts-jsonrpc" | "typescript_jsonrpc" | "typescript-jsonrpc" => {
                "typescript-jsonrpc"
            }
            "ts_rest" | "ts-rest" | "typescript_rest" | "typescript-rest" => "typescript-rest",
            "go" | "golang" => "go",
            "go_rest" | "go-rest" => "go-rest",
            "go_jsonrpc" | "go-jsonrpc" | "golang_jsonrpc" | "golang-jsonrpc" => "go-jsonrpc",
            "openapi" => "openapi",
            "openrpc" | "open-rpc" => "openrpc",
            "mcp" => "mcp",
            "version_map" | "version-map" => "version-map",
            custom => custom,
        }
    }

    /// Returns the canonical generator name for this request.
    pub(crate) fn canonical_lang(&self) -> &str {
        Self::canonicalize_lang(&self.lang)
    }

    /// Whether the selected generator has client/server side switches.
    pub(crate) fn has_client_server_sides(&self) -> bool {
        CLIENT_SERVER_LANGS.contains(&self.canonical_lang())
    }

    /// Enforces the shared request contract across CLI and bundled backends.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        let lang = self.canonical_lang();
        if self.inputs.is_empty() {
            return Err(Error::Config(
                "xidl-build: compile requires at least one input file or library directory"
                    .to_string(),
            ));
        }
        if self.api_version.is_some() && self.api_versions.is_some() {
            return Err(Error::Config(
                "xidl-build: --api-version and --api-versions cannot be set together".to_string(),
            ));
        }
        let client_server_lang = self.has_client_server_sides();
        if client_server_lang && !self.client && !self.server {
            return Err(Error::Config(format!(
                "xidl-build: generator '{lang}' cannot express client=false and server=false; \
                 enable at least one side"
            )));
        }
        if !client_server_lang && self.mock {
            return Err(Error::Config(format!(
                "xidl-build: generator '{lang}' does not accept --mock"
            )));
        }
        for key in self.target_options.keys() {
            match key.as_str() {
                OPENAPI_VERSION_OPTION => {
                    if lang != "openapi" {
                        return Err(Error::Config(format!(
                            "xidl-build: generator '{lang}' does not accept openapi_version \
                             (--version is only supported by the 'openapi' generator)"
                        )));
                    }
                }
                unknown => {
                    return Err(Error::Config(format!(
                        "xidl-build: generator '{lang}' does not support target option '{unknown}'"
                    )));
                }
            }
        }
        Ok(())
    }
}
