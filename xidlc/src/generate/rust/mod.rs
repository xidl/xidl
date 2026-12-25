mod bitmask_dcl;
mod bitset_dcl;
mod const_dcl;
mod constr_type;
mod definition;
mod deprecation;
mod enum_dcl;
mod exception_dcl;
mod integer;
mod render;
mod spec;
mod struct_dcl;
mod type_dcl;
pub(crate) mod types;
mod union_def;
pub(crate) mod util;

pub use render::{RustRender, RustRenderOutput, RustRenderer};
pub(crate) use render::{RustRenderScope, RustScopedNameResolver};

use crate::error::IdlcResult;
use crate::jsonrpc::{Artifact, ArtifactFile};
use std::path::Path;
use xidl_parser::hir;
use xidl_parser::hir::ParserProperties;

/// Generates Rust model artifacts from `spec` using `properties`.
pub fn generate_with_properties(
    spec: &hir::Specification,
    input_path: &Path,
    properties: &ParserProperties,
) -> IdlcResult<Vec<Artifact>> {
    let stem = input_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("output");
    let filename = format!("{stem}.rs");

    let renderer = RustRenderer::new(properties.clone())?.with_spec(spec);
    let output = spec.render(&renderer)?;
    let imports = renderer.referenced_imports(&output.source);
    let source = renderer.render_spec(&output.source, &imports)?;

    Ok(vec![Artifact::new_file(ArtifactFile {
        path: filename,
        content: source,
    })])
}

pub(crate) struct RustCodegen;

impl crate::generate::BuiltinCodegen for RustCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        Ok(crate::macros::hashmap! {
            crate::targets::ENABLE_METADATA_PROPERTY => true
        })
    }

    fn generate(
        &self,
        input_hir: crate::jsonrpc::CodegenInput,
        input: String,
        props: ::xidl_parser::hir::ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let hir = input_hir.try_into_rpc_hir()?;
        generate_with_properties(&hir, Path::new(&input), &props)
    }
}

#[cfg(test)]
mod tests;
