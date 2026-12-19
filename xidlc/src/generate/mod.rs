#[cfg(any(
    feature = "gen-typescript-rest-adapters",
    feature = "gen-rust-axum-adapters"
))]
pub(crate) mod adapter;
mod const_expr;
#[cfg(feature = "gen-go")]
pub mod go;
#[cfg(feature = "gen-go-rest")]
pub mod go_rest;
pub mod hir_gen;
#[cfg(any(feature = "gen-go", feature = "gen-rust"))]
mod integer_expr;
#[cfg(feature = "gen-json-schema")]
pub(crate) mod json_schema;
pub mod jsonrpc_hir_gen;
#[cfg(feature = "gen-openapi")]
pub mod openapi;
#[cfg(feature = "gen-openrpc")]
pub mod openrpc;
pub mod rest_hir_gen;
#[cfg(feature = "gen-rust")]
pub mod rust;
#[cfg(feature = "gen-rust-axum")]
pub mod rust_axum;
#[cfg(feature = "gen-rust-axum-adapters")]
pub(crate) mod rust_axum_adapters;
#[cfg(feature = "gen-rust-jsonrpc")]
pub mod rust_jsonrpc;
#[cfg(feature = "gen-typescript-rest-adapters")]
pub(crate) mod ts_rest_adapters;
pub mod typed_ast_gen;
#[cfg(feature = "gen-typescript")]
pub mod typescript;
#[cfg(feature = "gen-typescript-rest")]
pub mod typescript_rest;
pub(crate) mod utils;
pub(crate) mod versioning;
pub use const_expr::render_const_expr;

impl crate::jsonrpc::Plugin {
    /// Checks target constraints that require the whole graph before any unit is emitted.
    pub(crate) fn validate_graph(
        &self,
        graph: &crate::units::UnitGraph,
        props: &xidl_parser::hir::ParserProperties,
    ) -> crate::error::IdlcResult<()> {
        match (self, graph, props) {
            #[cfg(feature = "gen-json-schema")]
            (Self::JsonSchema, graph, props) => {
                json_schema::JsonSchemaCodegen::validate_graph(graph, props)
            }
            _ => Ok(()),
        }
    }
}
