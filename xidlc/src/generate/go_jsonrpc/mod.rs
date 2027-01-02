//! Go JSON-RPC 2.0 client, server, and wire-type code generator.

mod builder;
mod context;
mod model;
mod names;
mod render;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;

use crate::error::{IdlcError, IdlcResult};
use crate::generate::go::{GoFile, GoGeneratorOptions};
use crate::jsonrpc::{Artifact, ArtifactFile, ArtifactHir};
use crate::macros::hashmap;
use builder::InterfaceModelBuilder;
use context::GoJsonRpcContext;
pub use model::GoJsonRpcSpecView;
pub use render::GoJsonRpcRenderer;
use xidl_parser::hir::{self, ParserProperties};
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;

/// Client/server side selection for `go-jsonrpc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GoJsonRpcRenderMode {
    /// Emit typed Go JSON-RPC client stubs.
    pub(crate) enable_client: bool,
    /// Emit typed Go JSON-RPC service interfaces and handlers.
    pub(crate) enable_server: bool,
}

impl GoJsonRpcRenderMode {
    /// Parses client and server switches from `props`, rejecting an empty selection.
    pub(crate) fn from_properties(props: &HashMap<String, serde_json::Value>) -> IdlcResult<Self> {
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
                "go-jsonrpc requires enable_client or enable_server",
            ));
        }
        Ok(Self {
            enable_client,
            enable_server,
        })
    }
}

/// Coordinates Go JSON-RPC 2.0 interface and shared Go model artifact generation.
pub struct GoJsonRpcGenerator;

impl GoJsonRpcGenerator {
    /// Generates Go JSON-RPC 2.0 artifacts for `document`.
    pub fn generate(
        document: JsonRpcHirDocument,
        input_path: &Path,
        props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<Vec<Artifact>> {
        let mode = GoJsonRpcRenderMode::from_properties(&props)?;
        let explicit = match document.document.package.as_deref() {
            Some(name) => Some(name),
            None if Self::has_empty_package(&document.spec.0) => Some(""),
            None => None,
        };
        let GoFile { package, stem } = GoFile::new(input_path, &props, explicit)?;
        let mut artifacts = Vec::new();

        if !document.interfaces.is_empty() {
            let content = Self::render_document(&document, &package, mode, &props)?;
            artifacts.push(Artifact::new_file(ArtifactFile {
                path: format!("{stem}_jsonrpc.go"),
                content,
            }));
        }

        let enable_metadata = props
            .get(crate::targets::ENABLE_METADATA_PROPERTY)
            .cloned()
            .unwrap_or_else(|| serde_json::Value::from(true));

        let models = crate::generate::utils::strip_interface_operations(document.spec);
        if !models.0.is_empty() {
            let model_props = GoGeneratorOptions {
                enable_interfaces: false,
                allow_versioned_modules: true,
                stdlib_json: true,
                package: Some(package),
            }
            .into_properties(enable_metadata);
            artifacts.push(Artifact::new_hir(ArtifactHir {
                lang: "go".into(),
                hir: models,
                props: model_props,
            }));
        }

        Ok(artifacts)
    }

    fn render_document(
        document: &JsonRpcHirDocument,
        package: &str,
        mode: GoJsonRpcRenderMode,
        props: &ParserProperties,
    ) -> IdlcResult<String> {
        let ctx = GoJsonRpcContext::new(document, props);
        let builder = InterfaceModelBuilder::new(&ctx);
        let interfaces = document
            .interfaces
            .iter()
            .map(|iface| builder.build(iface))
            .collect();
        let mut opt = crate::targets::TemplateProperties::sanitize(props);
        opt.insert(
            crate::targets::ENABLE_CLIENT_PROPERTY.to_string(),
            mode.enable_client.into(),
        );
        opt.insert(
            crate::targets::ENABLE_SERVER_PROPERTY.to_string(),
            mode.enable_server.into(),
        );
        let view = GoJsonRpcSpecView {
            package_name: package.to_string(),
            opt,
            imports: ctx.imports(),
            interfaces,
        };
        GoJsonRpcRenderer::new()?.render_spec(&view)
    }

    fn has_empty_package(definitions: &[hir::Definition]) -> bool {
        definitions.iter().any(|item| match item {
            hir::Definition::Pragma(hir::Pragma::XidlcPackage(value)) => value.is_empty(),
            hir::Definition::ModuleDcl(module) => Self::has_empty_package(&module.definition),
            _ => false,
        })
    }
}

pub(crate) struct GoJsonRpcCodegen;

impl crate::generate::BuiltinCodegen for GoJsonRpcCodegen {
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
        GoJsonRpcGenerator::generate(jsonrpc_hir, Path::new(&path), props)
    }
}
