//! Built-in MCP (Model Context Protocol) Tool Schema generator backend.

#[cfg(test)]
mod tests;

mod catalog;
mod defs;
mod schema;
mod tools;
mod units;

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Map, Value, json};
use xidl_parser::hir::ParserProperties;
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;
use xidl_parser::versioning::{API_VERSION_PROPERTY, LAYOUT_PER_VERSION, VERSION_LAYOUT_PROPERTY};

use crate::error::IdlcResult;
use crate::jsonrpc::{Artifact, ArtifactFile, CodegenInput};
use crate::targets::HIR_KIND_PROPERTY;

use catalog::SchemaCatalog;
use tools::ToolRenderer;
use units::DocumentUnits;

/// MCP specification version emitted in generated tool schema documents.
pub const MCP_SCHEMA_VERSION: &str = "2025-03-26";

/// In-process built-in codegen backend for MCP tool schema JSON documents.
pub(crate) struct McpCodegen;

impl crate::generate::BuiltinCodegen for McpCodegen {
    fn get_engine_version(&self) -> IdlcResult<String> {
        Ok("*".to_string())
    }

    fn get_properties(&self) -> IdlcResult<ParserProperties> {
        Ok(HashMap::from([
            (
                HIR_KIND_PROPERTY.to_string(),
                Value::String("jsonrpc".to_string()),
            ),
            (
                VERSION_LAYOUT_PROPERTY.to_string(),
                Value::String(LAYOUT_PER_VERSION.to_string()),
            ),
        ]))
    }

    fn generate(
        &self,
        input_hir: CodegenInput,
        path: String,
        props: ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        let hir = input_hir.try_into_jsonrpc_hir()?;
        let units = DocumentUnits::of(&props)?;
        let stem = Path::new(&path)
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("mcp");
        let api_version = props.get(API_VERSION_PROPERTY).and_then(Value::as_str);
        let options = RenderOptions {
            stem,
            api_version,
            units: &units,
        };
        let document = McpDocument::render(&hir, &options)?;
        let content = serde_json::to_string_pretty(&document)?;
        let output_path = DocumentUnits::document_filename(stem, api_version);
        Ok(vec![Artifact::new_file(ArtifactFile {
            path: output_path,
            content,
        })])
    }
}

/// Inputs controlling server metadata and import rewriting for [`McpDocument`].
pub(crate) struct RenderOptions<'a> {
    pub(crate) stem: &'a str,
    pub(crate) api_version: Option<&'a str>,
    pub(crate) units: &'a DocumentUnits,
}

/// Renders a projected [`JsonRpcHirDocument`] into an MCP tool schema JSON value.
pub(crate) struct McpDocument;

impl McpDocument {
    /// Renders `doc` into a deterministic MCP `2025-03-26` JSON document.
    pub(crate) fn render(
        doc: &JsonRpcHirDocument,
        options: &RenderOptions<'_>,
    ) -> IdlcResult<Value> {
        let catalog = SchemaCatalog::build(&doc.spec, options.units)?;
        let renderer = ToolRenderer::new(&catalog);

        let mut tools = Vec::new();
        for interface in &doc.interfaces {
            tools.extend(renderer.render_interface(interface)?);
        }
        tools.sort_by(|left, right| {
            let left_key = Self::tool_sort_key(left);
            let right_key = Self::tool_sort_key(right);
            left_key.cmp(&right_key)
        });

        let server_name = doc
            .document
            .package
            .as_deref()
            .filter(|value| !value.is_empty())
            .or_else(|| (!options.stem.is_empty()).then_some(options.stem))
            .unwrap_or("xidl");
        let server_version = doc
            .document
            .version
            .as_deref()
            .filter(|value| !value.is_empty())
            .or(options.api_version.filter(|value| !value.is_empty()))
            .unwrap_or("0.1.0");

        let mut out = json!({
            "mcp_schema_version": MCP_SCHEMA_VERSION,
            "server": {
                "name": server_name,
                "version": server_version,
            },
            "tools": tools,
        });

        if options.units.preserve_exports() && !catalog.schemas().is_empty() {
            let defs: Map<String, Value> = catalog
                .schemas()
                .iter()
                .map(|(name, schema)| (name.clone(), schema.clone()))
                .collect();
            out["$defs"] = Value::Object(defs);
        }

        options.units.rewrite(&mut out, catalog.schemas());
        Ok(out)
    }

    fn tool_sort_key(tool: &Value) -> (&str, &str) {
        let name = tool.get("name").and_then(Value::as_str).unwrap_or_default();
        let method = tool
            .get("x-xidl-method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        (name, method)
    }
}
