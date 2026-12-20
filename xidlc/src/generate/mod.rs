#[cfg(any(
    feature = "gen-typescript-rest-adapters",
    feature = "gen-rust-axum-adapters"
))]
pub(crate) mod adapter;
#[cfg(feature = "gen-go")]
pub mod go;
#[cfg(feature = "gen-go-rest")]
pub mod go_rest;
pub mod hir_gen;
#[cfg(any(feature = "gen-go", feature = "gen-rust"))]
mod integer_expr;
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
pub use xidl_parser::hir::render_const_expr;

use xidl_parser::pipeline::{ProjectedHir, VersionedProjection};
use xidl_parser::semantic::wire_shape::{WireImports, WireRequirement};

impl crate::jsonrpc::Plugin {
    fn wire_support(&self) -> &'static [WireRequirement] {
        match self {
            Self::TypedAst
            | Self::Hir
            | Self::RestHir
            | Self::JsonRpcHir
            | Self::VersionMap
            | Self::Openapi
            | Self::Rust
            | Self::Axum
            | Self::RustJsonRpc
            | Self::Go
            | Self::GoRest
            | Self::Typescript
            | Self::TypescriptRest => {
                &[WireRequirement::InternalTag, WireRequirement::ClosedObject]
            }
            _ => &[],
        }
    }

    pub(crate) fn validate_wire_shapes(
        &self,
        projections: &[VersionedProjection],
        props: &xidl_parser::hir::ParserProperties,
    ) -> crate::error::IdlcResult<()> {
        let supported = self.wire_support();
        let imports = if matches!(self, Self::Typescript | Self::TypescriptRest) {
            WireImports::from_properties(props)?
        } else {
            WireImports::default()
        };
        for projection in projections {
            let spec = match &projection.hir {
                ProjectedHir::Rpc(spec) => spec,
                ProjectedHir::Http(doc) => &doc.spec,
                ProjectedHir::JsonRpc(doc) => &doc.spec,
            };
            let shapes = imports.shapes(spec);
            for (path, requirement) in shapes.requirements() {
                if supported.contains(&requirement) {
                    #[cfg(feature = "gen-typescript")]
                    if requirement == WireRequirement::InternalTag
                        && matches!(self, Self::Typescript | Self::TypescriptRest)
                    {
                        typescript::TypescriptCodegen::validate_tag(
                            self.canonical_name(),
                            path,
                            &shapes,
                        )?;
                    }
                    continue;
                }
                let annotation = match requirement {
                    WireRequirement::ClosedObject => "@final (or @extensibility(FINAL))",
                    WireRequirement::InternalTag => "@discriminator",
                };
                let version = projection
                    .version
                    .as_ref()
                    .map(|version| format!(" in version '{}'", version.ident))
                    .unwrap_or_default();
                return Err(crate::error::IdlcError::rpc(format!(
                    "{}: '{path}'{version} requires {annotation}, which this target does not support",
                    self.canonical_name()
                )));
            }
        }
        Ok(())
    }
}
