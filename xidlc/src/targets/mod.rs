//! Built-in codegen target descriptors and shared property keys.

#[cfg(any(feature = "gen-openapi", feature = "cli"))]
mod openapi;
mod properties;

#[cfg(any(feature = "gen-openapi", feature = "cli"))]
pub(crate) use openapi::OpenApiFilename;
pub use properties::{
    ENABLE_CLIENT_PROPERTY, ENABLE_METADATA_PROPERTY, ENABLE_SERVER_PROPERTY,
    GENERATION_SCOPE_PROPERTY, HIR_KIND_PROPERTY, IDL_PROPERTY, MOCK_PROPERTY, MOUNT_PROPERTY,
    OPENAPI_VERSION_PROPERTY, TARGET_LANG_PROPERTY, TemplateProperties, VERSION_MAP_PROPERTY,
    XIDLC_SHORTHASH_PROPERTY, XIDLC_VERSION_PROPERTY,
};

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
    /// TypeScript definitions.
    Typescript,
    /// TypeScript JSON-RPC client and server.
    TypescriptJsonRpc,
    /// TypeScript REST client and server.
    TypescriptRest,
    /// Go definitions.
    Go,
    /// Go REST client and server.
    GoRest,
    /// Go JSON-RPC client and server.
    GoJsonRpc,
    /// OpenAPI document.
    Openapi,
    /// OpenRPC document.
    Openrpc,
    /// MCP tool schema document.
    Mcp,
    /// Version map document.
    VersionMap,
    /// External `xidl-<lang>` plugin.
    Custom(String),
}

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
            "ts" | "typescript" => Self::Typescript,
            "ts_jsonrpc" | "ts-jsonrpc" | "typescript_jsonrpc" | "typescript-jsonrpc" => {
                Self::TypescriptJsonRpc
            }
            "ts_rest" | "ts-rest" | "typescript_rest" | "typescript-rest" => Self::TypescriptRest,
            "go" | "golang" => Self::Go,
            "go_rest" | "go-rest" => Self::GoRest,
            "go_jsonrpc" | "go-jsonrpc" | "golang_jsonrpc" | "golang-jsonrpc" => Self::GoJsonRpc,
            "openapi" => Self::Openapi,
            "openrpc" | "open-rpc" => Self::Openrpc,
            "mcp" => Self::Mcp,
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
            Self::Typescript => "typescript",
            Self::TypescriptJsonRpc => "typescript-jsonrpc",
            Self::TypescriptRest => "typescript-rest",
            Self::Go => "go",
            Self::GoRest => "go-rest",
            Self::GoJsonRpc => "go-jsonrpc",
            Self::Openapi => "openapi",
            Self::Openrpc => "openrpc",
            Self::Mcp => "mcp",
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
            Self::TypescriptJsonRpc | Self::GoJsonRpc => (true, true),
            Self::TypescriptRest => (true, false),
            _ => (false, true),
        }
    }

    /// Reports whether this descriptor names a built-in compiler target.
    pub fn is_builtin(&self) -> bool {
        !matches!(self, Self::Custom(_))
    }
}

impl From<&str> for Plugin {
    fn from(name: &str) -> Self {
        Self::from_name(name)
    }
}

#[cfg(test)]
mod tests;
