//! MCP 2025-03-26 tool object assembly from projected JSON-RPC interfaces.

use std::collections::HashSet;

use serde_json::{Map, Value, json};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{
    JsonRpcField, JsonRpcInterface, JsonRpcMethod, JsonRpcMethodKind, JsonRpcMethodSource,
};

use crate::error::IdlcResult;
use crate::generate::utils::has_annotation;

use super::catalog::SchemaCatalog;
use super::defs::DefsCollector;
use super::schema::SchemaMeta;

/// Streaming mode rendered under `x-xidl-stream`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamMode {
    Server,
    Client,
    Bidi,
}

impl StreamMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Client => "client",
            Self::Bidi => "bidi",
        }
    }

    fn extension(self) -> Value {
        json!({
            "mode": self.as_str(),
            "codec": "json",
            "delivery": "direct",
        })
    }
}

/// Shared context for rendering every method on one [`JsonRpcInterface`].
struct InterfaceContext<'a> {
    interface: &'a JsonRpcInterface,
    scope: Vec<String>,
    watch_getters: HashSet<&'a str>,
}

/// Renders projected `JsonRpcInterface` methods into standalone MCP tool entries.
pub(super) struct ToolRenderer<'a> {
    catalog: &'a SchemaCatalog,
    defs: DefsCollector<'a>,
}

impl<'a> ToolRenderer<'a> {
    /// Creates a renderer backed by `catalog`.
    pub(super) fn new(catalog: &'a SchemaCatalog) -> Self {
        Self {
            catalog,
            defs: DefsCollector::new(catalog.schemas()),
        }
    }

    /// Renders every callable method on `interface` into MCP Tool JSON objects.
    pub(super) fn render_interface(&self, interface: &JsonRpcInterface) -> IdlcResult<Vec<Value>> {
        let watch_getters: HashSet<&str> = interface
            .watch_methods
            .iter()
            .map(|method| method.getter_name.as_str())
            .collect();
        let mut scope = interface.module_path.clone();
        scope.push(interface.ident.clone());
        let ctx = InterfaceContext {
            interface,
            scope,
            watch_getters,
        };

        let mut tools = Vec::new();
        for method in &interface.methods {
            if matches!(method.source, JsonRpcMethodSource::AttributeStreamSource) {
                continue;
            }
            tools.push(self.render_method(&ctx, method)?);
        }
        Ok(tools)
    }

    /// Converts an RPC method name into an MCP-safe `[A-Za-z0-9_-]` tool name.
    pub(super) fn sanitize_name(rpc_name: &str) -> String {
        let normalized = rpc_name.replace("::", "_");
        let sanitized: String = normalized
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        if sanitized.is_empty() {
            "tool".to_string()
        } else {
            sanitized
        }
    }

    fn render_method(
        &self,
        ctx: &InterfaceContext<'_>,
        method: &JsonRpcMethod,
    ) -> IdlcResult<Value> {
        let mut levels: Vec<&[hir::Annotation]> = Vec::new();
        levels.push(method.annotations.as_slice());
        levels.push(ctx.interface.annotations.as_slice());
        levels.extend(
            self.catalog
                .enclosing_annotations(&ctx.interface.module_path),
        );
        let deprecated = SchemaMeta::effective_deprecation(&levels)?;

        let mut tool = Map::new();
        tool.insert(
            "name".to_string(),
            Value::String(Self::sanitize_name(&method.rpc_name)),
        );
        if let Some(description) = SchemaMeta::merge_deprecation_note(
            SchemaMeta::doc_text(&method.annotations),
            deprecated.as_ref(),
        ) {
            tool.insert("description".to_string(), Value::String(description));
        }

        let input_schema = self.build_object_schema(&ctx.scope, &method.request_fields)?;
        tool.insert("inputSchema".to_string(), input_schema);

        if !method.response_fields.is_empty() {
            let output_schema = self.build_object_schema(&ctx.scope, &method.response_fields)?;
            tool.insert("outputSchema".to_string(), output_schema);
        }

        if let Some(annotations) = Self::infer_annotations(method) {
            tool.insert("annotations".to_string(), annotations);
        }

        if let Some(info) = deprecated {
            tool.insert("x-xidl-deprecated".to_string(), Value::Bool(true));
            if info.since.is_some() || info.after.is_some() {
                tool.insert(
                    "x-xidl-deprecated-note".to_string(),
                    Value::String(info.note()),
                );
            }
        }

        let is_watch_getter = ctx.watch_getters.contains(method.name.as_str());
        if let Some(stream) = Self::stream_extension(method, is_watch_getter) {
            tool.insert("x-xidl-stream".to_string(), stream);
        }

        tool.insert(
            "x-xidl-method".to_string(),
            Value::String(method.rpc_name.clone()),
        );
        Ok(Value::Object(tool))
    }

    fn build_object_schema(&self, scope: &[String], fields: &[JsonRpcField]) -> IdlcResult<Value> {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for field in fields {
            let wire_name =
                hir::field_rename(&field.annotations).unwrap_or_else(|| field.wire_name.clone());
            let mut schema = self.catalog.schema_for_type(scope, &field.ty)?;
            let constraints = SchemaMeta::constraints_from_annotations(&field.annotations);
            SchemaMeta::apply_constraints(&mut schema, constraints.as_ref());
            let deprecated = SchemaMeta::deprecation(&field.annotations)?;
            SchemaMeta::apply_doc_and_deprecation(
                &mut schema,
                SchemaMeta::doc_text(&field.annotations),
                deprecated.as_ref(),
            );
            properties.insert(wire_name.clone(), schema);
            if field.required {
                required.push(Value::String(wire_name));
            }
        }

        let mut object = Map::new();
        object.insert("type".to_string(), Value::String("object".to_string()));
        object.insert("properties".to_string(), Value::Object(properties));
        if !required.is_empty() {
            object.insert("required".to_string(), Value::Array(required));
        }
        object.insert("additionalProperties".to_string(), Value::Bool(false));

        let mut root = Value::Object(object);
        self.defs.attach_defs(&mut root);
        Ok(root)
    }

    fn infer_annotations(method: &JsonRpcMethod) -> Option<Value> {
        let read_only = has_annotation(&method.annotations, "get")
            || has_annotation(&method.annotations, "head")
            || has_annotation(&method.annotations, "options")
            || matches!(method.source, JsonRpcMethodSource::AttributeGet);
        let destructive = has_annotation(&method.annotations, "delete");
        let idempotent = read_only || destructive || has_annotation(&method.annotations, "put");

        if !read_only && !destructive && !idempotent {
            return None;
        }
        let mut map = Map::new();
        map.insert("readOnlyHint".to_string(), Value::Bool(read_only));
        if read_only {
            map.insert("destructiveHint".to_string(), Value::Bool(false));
        } else if destructive {
            map.insert("destructiveHint".to_string(), Value::Bool(true));
        }
        map.insert("idempotentHint".to_string(), Value::Bool(idempotent));
        Some(Value::Object(map))
    }

    fn stream_extension(method: &JsonRpcMethod, is_watch_getter: bool) -> Option<Value> {
        let mode = match method.kind {
            JsonRpcMethodKind::ServerStream | JsonRpcMethodKind::StreamSource => {
                Some(StreamMode::Server)
            }
            JsonRpcMethodKind::ClientStream => Some(StreamMode::Client),
            JsonRpcMethodKind::BidiStream => Some(StreamMode::Bidi),
            JsonRpcMethodKind::Unary
                if is_watch_getter
                    && matches!(method.source, JsonRpcMethodSource::AttributeGet) =>
            {
                Some(StreamMode::Server)
            }
            JsonRpcMethodKind::Unary => None,
        };
        mode.map(StreamMode::extension)
    }
}
