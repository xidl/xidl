mod context;
mod definitions;
mod exceptions;
mod interface;
mod renderer;
mod scope;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;

use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::{Artifact, ArtifactFile};
use crate::macros::hashmap;
use context::{RenderFlags, SpecFileContext};
use definitions::DefinitionBuilder;
use exceptions::ExceptionCatalog;
use interface::RootImportUsage;
pub use renderer::TypescriptJsonRpcRenderer;
use scope::TypeScope;
use xidl_parser::hir::ParserProperties;
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;

/// Orchestrates TypeScript JSON-RPC 2.0 source generation for one compilation unit.
pub struct TypescriptJsonRpcGenerator;

impl TypescriptJsonRpcGenerator {
    /// Generates TypeScript JSON-RPC 2.0 artifacts from `document`.
    pub fn generate(
        document: JsonRpcHirDocument,
        input_path: &Path,
        props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<Artifact>> {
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
                "typescript-jsonrpc requires enable_client or enable_server",
            ));
        }

        let file_stem = input_path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .ok_or_else(|| IdlcError::rpc("typescript-jsonrpc: invalid input file path"))?;

        let mut renderer = TypescriptJsonRpcRenderer::new()?;
        renderer.extend(&props);

        let scope = TypeScope::from_spec(&document.spec);
        let exceptions = ExceptionCatalog::from_spec(&document.spec);
        let flags = RenderFlags {
            enable_client,
            enable_server,
        };
        let mut roots = RootImportUsage::default();
        let blocks = DefinitionBuilder {
            renderer: &renderer,
            scope: &scope,
            exceptions: &exceptions,
            flags,
        }
        .render_document(&document, &mut roots)?;

        let imports = renderer.referenced_imports(&blocks);
        let raw = renderer.render_template(
            "spec.ts.j2",
            &SpecFileContext {
                file_stem: file_stem.to_string(),
                imports,
                root_import: roots.type_import || roots.value_import,
                root_value_import: roots.value_import,
                has_interfaces: !document.interfaces.is_empty(),
                enable_client,
                enable_server,
                blocks,
            },
        )?;
        let content = Self::format_source(&raw);

        Ok(vec![Artifact::new_file(ArtifactFile {
            path: format!("{file_stem}.ts"),
            content,
        })])
    }

    fn format_source(source: &str) -> String {
        if source.trim().is_empty() {
            return source.to_string();
        }
        match crate::fmt::format_typescript_source(source) {
            Ok(formatted) => formatted,
            Err(_) => source.to_string(),
        }
    }
}

pub(crate) struct TypescriptJsonRpcCodegen;

impl crate::generate::BuiltinCodegen for TypescriptJsonRpcCodegen {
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
        props: ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let jsonrpc_hir = input_hir.try_into_jsonrpc_hir()?;
        TypescriptJsonRpcGenerator::generate(jsonrpc_hir, Path::new(&path), props)
    }
}
