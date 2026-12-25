pub(crate) mod definition;
mod render;
mod renderer;
mod spec;

use crate::error::IdlcResult;
use crate::jsonrpc::Artifact;
use crate::jsonrpc::ArtifactFile;
use crate::macros::hashmap;
use std::collections::HashMap;
use std::path::Path;
use xidl_parser::hir;
use xidl_parser::hir::ParserProperties;

pub use render::{TypescriptRender, TypescriptRenderOutput, TypescriptRenderer};

/// Generates TypeScript type definitions and Zod schemas from `spec`.
pub fn generate(
    spec: hir::Specification,
    input_path: &Path,
    props: HashMap<String, serde_json::Value>,
) -> IdlcResult<Vec<Artifact>> {
    let file_name = input_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("output");

    let mut renderer = TypescriptRenderer::new()?;
    renderer.extend(&props);
    let ts = spec.render(file_name, &renderer)?;
    Ok(vec![
        Artifact::new_file(ArtifactFile {
            path: format!("{file_name}.d.ts"),
            content: ts.types,
        }),
        Artifact::new_file(ArtifactFile {
            path: format!("{file_name}.zod.ts"),
            content: ts.zod,
        }),
    ])
}

pub(crate) struct TypescriptCodegen;

impl crate::generate::BuiltinCodegen for TypescriptCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        Ok(hashmap! {
            crate::targets::ENABLE_METADATA_PROPERTY => true
        })
    }

    fn generate(
        &self,
        input_hir: crate::jsonrpc::CodegenInput,
        path: String,
        props: ::xidl_parser::hir::ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let hir = input_hir.try_into_rpc_hir()?;
        generate(hir, Path::new(&path), props)
    }
}
