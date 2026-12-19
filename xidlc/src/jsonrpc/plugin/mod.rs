/// Built-in generator targets and their canonical names.
///
/// The descriptor is shared by the CLI, driver, and IR stages so a target has
/// one name, one alias table, and one default client/server role selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plugin {
    /// Projected RPC HIR.
    Hir,
    /// Projected REST HIR.
    RestHir,
    /// Projected JSON-RPC HIR.
    JsonRpcHir,
    /// Parsed typed AST.
    TypedAst,
    /// Rust definitions.
    Rust,
    /// Rust JSON-RPC definitions.
    RustJsonRpc,
    /// Rust Axum HTTP server.
    Axum,
    /// Rust Axum version adapters.
    RustAxumAdapters,
    /// TypeScript definitions.
    Typescript,
    /// TypeScript REST client and server.
    TypescriptRest,
    /// TypeScript REST version adapters.
    TypescriptRestAdapters,
    /// Go definitions.
    Go,
    /// Go REST client and server.
    GoRest,
    /// Standalone JSON Schema document.
    JsonSchema,
    /// OpenAPI document.
    Openapi,
    /// OpenRPC document.
    Openrpc,
    /// Version map document.
    VersionMap,
    /// External `xidl-<lang>` plugin.
    Custom(String),
}

/// Caller-provided URI template for standalone JSON Schema identifiers.
pub const JSON_SCHEMA_ID_PROPERTY: &str = "json_schema_id";

/// Generator property selecting the OpenAPI document version.
pub const OPENAPI_VERSION_PROPERTY: &str = "openapi_version";

impl Plugin {
    /// Resolves a target name or alias without interpreting it as JSON.
    pub fn from_name(name: &str) -> Self {
        match name {
            "hir" => Self::Hir,
            "rest_hir" | "rest-hir" => Self::RestHir,
            "jsonrpc_hir" | "jsonrpc-hir" => Self::JsonRpcHir,
            "typed_ast" | "typed-ast" => Self::TypedAst,
            "rs" | "rust" => Self::Rust,
            "rust_jsonrpc" | "rust-jsonrpc" | "rs_jsonrpc" | "rs-jsonrpc" => Self::RustJsonRpc,
            "axum" | "rust_axum" | "rust-axum" | "rs_axum" | "rs-axum" => Self::Axum,
            "rust_axum_adapters" | "rust-axum-adapters" => Self::RustAxumAdapters,
            "ts" | "typescript" => Self::Typescript,
            "ts_rest" | "ts-rest" | "typescript_rest" | "typescript-rest" => Self::TypescriptRest,
            "ts_rest_adapters"
            | "ts-rest-adapters"
            | "typescript_rest_adapters"
            | "typescript-rest-adapters" => Self::TypescriptRestAdapters,
            "go" | "golang" => Self::Go,
            "go_rest" | "go-rest" => Self::GoRest,
            "json-schema" | "json_schema" => Self::JsonSchema,
            "openapi" => Self::Openapi,
            "openrpc" | "open-rpc" => Self::Openrpc,
            "version_map" | "version-map" => Self::VersionMap,
            custom => Self::Custom(custom.to_owned()),
        }
    }

    /// Canonical target name used in properties and session cache keys.
    pub fn canonical_name(&self) -> &str {
        match self {
            Self::Hir => "hir",
            Self::RestHir => "rest-hir",
            Self::JsonRpcHir => "jsonrpc-hir",
            Self::TypedAst => "typed-ast",
            Self::Rust => "rust",
            Self::RustJsonRpc => "rust-jsonrpc",
            Self::Axum => "rust-axum",
            Self::RustAxumAdapters => "rust-axum-adapters",
            Self::Typescript => "typescript",
            Self::TypescriptRest => "typescript-rest",
            Self::TypescriptRestAdapters => "typescript-rest-adapters",
            Self::Go => "go",
            Self::GoRest => "go-rest",
            Self::JsonSchema => "json-schema",
            Self::Openapi => "openapi",
            Self::Openrpc => "openrpc",
            Self::VersionMap => "version-map",
            Self::Custom(lang) => lang,
        }
    }

    /// Canonical session cache key shared by every alias of a target.
    pub fn cache_key(&self) -> String {
        self.canonical_name().to_owned()
    }

    /// Default `--client` / `--server` roles when neither flag is supplied.
    pub fn default_client_server(&self) -> (bool, bool) {
        match self {
            Self::TypescriptRest => (true, false),
            _ => (false, true),
        }
    }
}

impl From<&str> for Plugin {
    fn from(name: &str) -> Self {
        Self::from_name(name)
    }
}

#[cfg(test)]
mod tests;
