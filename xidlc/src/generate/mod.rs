mod const_expr;
#[cfg(feature = "gen-go")]
pub mod go;
#[cfg(feature = "gen-go-jsonrpc")]
pub mod go_jsonrpc;
#[cfg(feature = "gen-go-rest")]
pub mod go_rest;
#[cfg(any(feature = "gen-go", feature = "gen-rust"))]
mod integer_expr;
#[cfg(feature = "gen-mcp")]
pub mod mcp;
#[cfg(feature = "gen-openapi")]
pub mod openapi;
#[cfg(feature = "gen-openrpc")]
pub mod openrpc;
#[cfg(feature = "gen-rust")]
pub mod rust;
#[cfg(feature = "gen-rust-axum")]
pub mod rust_axum;
#[cfg(feature = "gen-rust-jsonrpc")]
pub mod rust_jsonrpc;
#[cfg(feature = "gen-typescript")]
pub mod typescript;
#[cfg(feature = "gen-typescript-jsonrpc")]
pub mod typescript_jsonrpc;
#[cfg(feature = "gen-typescript-rest")]
pub mod typescript_rest;
pub(crate) mod utils;
#[cfg(any(feature = "gen-go", feature = "gen-rust-jsonrpc"))]
pub(crate) mod versioning;

pub use const_expr::render_const_expr;

use crate::error::IdlcResult;
use crate::jsonrpc::{Artifact, CodegenInput};
use crate::targets::Plugin;
use xidl_parser::hir::ParserProperties;

/// In-process built-in codegen backend preserving typed [`crate::error::IdlcError`] failures.
pub(crate) trait BuiltinCodegen: Send + Sync {
    /// Returns the semver requirement for the host `xidlc` version.
    fn get_engine_version(&self) -> IdlcResult<String>;

    /// Returns parser and pipeline properties requested by this backend.
    fn get_properties(&self) -> IdlcResult<ParserProperties>;

    /// Generates output or intermediate artifacts for `input`.
    fn generate(
        &self,
        input: CodegenInput,
        path: String,
        props: ParserProperties,
    ) -> IdlcResult<Vec<Artifact>>;
}

/// Registry constructing built-in code generation backends by target descriptor.
pub(crate) struct BuiltinRegistry;

impl BuiltinRegistry {
    /// Instantiates the compiled-in backend for `plugin`, or `None` if unavailable.
    pub(crate) fn spawn(plugin: &Plugin) -> Option<Box<dyn BuiltinCodegen>> {
        match plugin {
            #[cfg(feature = "gen-go")]
            Plugin::Go => Some(Box::new(go::GoCodegen)),
            #[cfg(feature = "gen-go-rest")]
            Plugin::GoRest => Some(Box::new(go_rest::GoRestCodegen)),
            #[cfg(feature = "gen-go-jsonrpc")]
            Plugin::GoJsonRpc => Some(Box::new(go_jsonrpc::GoJsonRpcCodegen)),
            #[cfg(feature = "gen-rust")]
            Plugin::Rust => Some(Box::new(rust::RustCodegen)),
            #[cfg(feature = "gen-rust-jsonrpc")]
            Plugin::RustJsonRpc => Some(Box::new(rust_jsonrpc::RustJsonRpcCodegen)),
            #[cfg(feature = "gen-rust-axum")]
            Plugin::Axum => Some(Box::new(rust_axum::RustAxumCodegen)),
            #[cfg(feature = "gen-openapi")]
            Plugin::Openapi => Some(Box::new(openapi::OpenApiCodegen)),
            #[cfg(feature = "gen-openrpc")]
            Plugin::Openrpc => Some(Box::new(openrpc::OpenRpcCodegen)),
            #[cfg(feature = "gen-mcp")]
            Plugin::Mcp => Some(Box::new(mcp::McpCodegen)),
            #[cfg(feature = "gen-typescript")]
            Plugin::Typescript => Some(Box::new(typescript::TypescriptCodegen)),
            #[cfg(feature = "gen-typescript-jsonrpc")]
            Plugin::TypescriptJsonRpc => {
                Some(Box::new(typescript_jsonrpc::TypescriptJsonRpcCodegen))
            }
            #[cfg(feature = "gen-typescript-rest")]
            Plugin::TypescriptRest => Some(Box::new(typescript_rest::TypescriptRestCodegen)),
            _ => None,
        }
    }
}
