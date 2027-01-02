mod definition;
mod exceptions;
mod ident;
mod interface;
mod render;
mod scope;
mod spec;
#[cfg(test)]
mod tests;

use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::{Artifact, ArtifactFile};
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
    let enable_client = props
        .get(crate::targets::ENABLE_CLIENT_PROPERTY)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let enable_server = props
        .get(crate::targets::ENABLE_SERVER_PROPERTY)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    if !enable_client && !enable_server {
        return Err(IdlcError::rpc(
            "rust-jsonrpc requires enable_client or enable_server",
        ));
    }

    let file_name = input_path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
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

    Ok(vec![Artifact::new_file(ArtifactFile {
        path: filename,
        content,
    })])
}

pub(crate) struct RustJsonRpcCodegen;

impl crate::generate::BuiltinCodegen for RustJsonRpcCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        Ok(hashmap! {
            crate::targets::HIR_KIND_PROPERTY => "jsonrpc",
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
        let jsonrpc_hir = input_hir.try_into_jsonrpc_hir()?;
        generate(jsonrpc_hir, Path::new(&path), props)
    }
}
