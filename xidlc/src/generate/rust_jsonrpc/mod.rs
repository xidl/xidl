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
use xidl_parser::hir;
use xidl_parser::hir::ParserProperties;
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;

pub use render::{JsonRpcRender, JsonRpcRenderOutput, JsonRpcRenderer};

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

    let non_interface = strip_interfaces(document.spec);
    if !non_interface.0.is_empty() {
        let props = hashmap! {
            "enable_render_header" => false,
            "enable_metadata" => false,
            "enable_serialize" => false,
            "enable_deserialize" => false,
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

impl crate::jsonrpc::Codegen for RustJsonRpcCodegen {
    fn get_engine_version(&self) -> Result<String, crate::jsonrpc::RpcError> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> Result<ParserProperties, crate::jsonrpc::RpcError> {
        Ok(hashmap! {
            "hir_kind" => "jsonrpc",
            "enable_render_header" => true,
            "enable_serialize" => true,
            "enable_deserialize" => true,
            "enable_metadata" => true
        })
    }

    fn generate(
        &self,
        input_hir: crate::jsonrpc::CodegenInput,
        path: String,
        props: ::xidl_parser::hir::ParserProperties,
    ) -> Result<Vec<Artifact>, crate::jsonrpc::RpcError> {
        let jsonrpc_hir = input_hir.try_into_jsonrpc_hir()?;
        generate(jsonrpc_hir, Path::new(&path), props)
            .map_err(|err| crate::jsonrpc::RpcError::new(err.to_string()))
    }
}

fn strip_interfaces(spec: hir::Specification) -> hir::Specification {
    fn strip_defs(defs: Vec<hir::Definition>) -> Vec<hir::Definition> {
        let mut out = Vec::new();
        for def in defs {
            match def {
                hir::Definition::InterfaceDcl(_) => {}
                hir::Definition::ModuleDcl(mut module) => {
                    module.definition = strip_defs(module.definition);
                    if !module.definition.is_empty() {
                        out.push(hir::Definition::ModuleDcl(module));
                    }
                }
                other => out.push(other),
            }
        }
        out
    }

    hir::Specification(strip_defs(spec.0))
}
