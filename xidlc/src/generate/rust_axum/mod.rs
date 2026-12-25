mod interface;
mod merged;
mod render;
mod scope;
mod transport;

use crate::error::IdlcResult;
use crate::jsonrpc::{Artifact, ArtifactFile};
use crate::macros::hashmap;
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;
use xidl_parser::hir::ParserProperties;

pub use render::{RustAxumRender, RustAxumRenderOutput, RustAxumRenderer};

/// Generates Rust Axum HTTP artifacts from a projected REST HIR document.
pub fn generate(
    rest_hir: xidl_parser::rest_hir::RestHirDocument,
    input_path: &Path,
    props: HashMap<String, serde_json::Value>,
) -> IdlcResult<Vec<Artifact>> {
    let spec = rest_hir.spec.clone();
    let file_name = input_path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| {
            crate::error::IdlcError::rpc(format!(
                "rust-axum generator requires a valid input file stem for '{}'",
                input_path.display()
            ))
        })?;
    let filename = format!("{file_name}.rs");

    let mut renderer = RustAxumRenderer::new()?;
    renderer.extend(&props, rest_hir.clone());

    let registry = transport::build_type_registry(&spec.0);
    let builder = merged::MergedAxumSpecBuilder::new(&renderer, registry);
    let definitions = builder.render(&spec)?;
    let imports = crate::generate::utils::referenced_imports(&props, &definitions, "::");

    let content = renderer.render_template(
        "spec.rs.j2",
        &json!({
            "definitions": definitions,
            "imports": imports,
        }),
    )?;

    Ok(vec![Artifact::new_file(ArtifactFile {
        path: filename,
        content,
    })])
}

pub(crate) struct RustAxumCodegen;

impl crate::generate::BuiltinCodegen for RustAxumCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        Ok(hashmap! {
            crate::targets::HIR_KIND_PROPERTY => "http",
            crate::targets::ENABLE_CLIENT_PROPERTY => true,
            crate::targets::ENABLE_SERVER_PROPERTY => true,
            crate::targets::ENABLE_METADATA_PROPERTY => true
        })
    }

    fn generate(
        &self,
        input_hir: crate::jsonrpc::CodegenInput,
        path: String,
        props: ::xidl_parser::hir::ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let rest_hir = input_hir.try_into_rest_hir()?;
        generate(rest_hir, Path::new(&path), props)
    }
}
