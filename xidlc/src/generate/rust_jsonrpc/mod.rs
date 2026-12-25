mod definition;
mod interface;
mod render;
mod spec;

use crate::error::IdlcResult;
use crate::jsonrpc::{Artifact, ArtifactFile, ArtifactHir};
use crate::macros::hashmap;
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;
use xidl_parser::hir::ParserProperties;
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;

pub use render::{JsonRpcRender, JsonRpcRenderOutput, JsonRpcRenderer};

/// Generates Rust JSON-RPC artifacts from a projected JSON-RPC HIR document.
pub fn generate(
    document: JsonRpcHirDocument,
    input_path: &Path,
    props: HashMap<String, serde_json::Value>,
) -> IdlcResult<Vec<Artifact>> {
    crate::generate::versioning::reject_versioned_modules("rust-jsonrpc", &props)?;
    let file_name = input_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("output");
    let filename = format!("{file_name}.rs");

    let mut renderer = JsonRpcRenderer::new()?;
    renderer.extend(&props);
    let output = document.render(&renderer)?;
    let imports = crate::generate::utils::referenced_imports(&props, &output.source, "::");

    let content = renderer.render_template(
        "spec.rs.j2",
        &json!({
            "definitions": output.source,
            "imports": imports,
        }),
    )?;

    let mut artifacts = vec![Artifact::new_file(ArtifactFile {
        path: filename,
        content,
    })];

    let non_interface = crate::generate::utils::strip_interfaces(document.spec);
    if !non_interface.0.is_empty() {
        let props = hashmap! {
            crate::targets::ENABLE_METADATA_PROPERTY => false,
            "enable_default_derive" => false,
            "bounded_runtime" => "::xidl_jsonrpc"
        };

        artifacts.push(Artifact::new_hir(ArtifactHir {
            lang: "rust".into(),
            hir: non_interface,
            props,
        }));
    }

    Ok(artifacts)
}

pub(crate) struct RustJsonRpcCodegen;

impl crate::generate::BuiltinCodegen for RustJsonRpcCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        Ok(hashmap! {
            crate::targets::HIR_KIND_PROPERTY => "jsonrpc",
            crate::targets::ENABLE_METADATA_PROPERTY => true
        })
    }

    fn generate(
        &self,
        input_hir: crate::jsonrpc::CodegenInput,
        path: String,
        props: ::xidl_parser::hir::ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let jsonrpc_hir = input_hir.try_into_jsonrpc_hir()?;
        generate(jsonrpc_hir, Path::new(&path), props)
    }
}
