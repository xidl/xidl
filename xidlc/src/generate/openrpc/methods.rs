use serde_json::{Map, Value, json};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{
    JsonRpcField, JsonRpcInterface, JsonRpcMethod, JsonRpcMethodKind, JsonRpcResponseKind,
};

use super::annotations::{OpenRpcAnnotations, StreamKind};
use super::context::OpenRpcContext;

impl OpenRpcContext {
    pub(super) fn render_method(
        &self,
        interface: &JsonRpcInterface,
        method: &JsonRpcMethod,
    ) -> Value {
        let mut scope = interface.module_path.clone();
        scope.push(interface.ident.clone());

        let params = method
            .request_fields
            .iter()
            .map(|field| self.render_param(&scope, field))
            .collect::<Vec<_>>();
        let is_oneway = method.kind == JsonRpcMethodKind::Unary
            && OpenRpcAnnotations::is_oneway(&method.annotations);

        let mut levels: Vec<&[hir::Annotation]> = Vec::new();
        levels.push(&method.annotations);
        levels.push(&interface.annotations);
        levels.extend(self.enclosing_module_annotations(&interface.module_path));
        let deprecated = OpenRpcAnnotations::effective_deprecated(&levels);

        let mut rendered = json!({
            "name": method.rpc_name,
            "paramStructure": "by-name",
            "params": params,
        });
        if !is_oneway {
            rendered["result"] = json!({
                "name": "result",
                "schema": self.method_result_schema(&scope, method),
            });
            let errors = self.exceptions.render_errors(self, interface, method);
            if !errors.is_empty() {
                rendered["errors"] = Value::Array(errors);
            }
        } else {
            rendered["x-xidl-oneway"] = Value::Bool(true);
        }

        if let Some(description) = OpenRpcAnnotations::merge_deprecation_note(
            OpenRpcAnnotations::doc_text(&method.annotations),
            deprecated.as_ref(),
        ) {
            rendered["description"] = Value::String(description);
        }
        if deprecated.is_some() {
            rendered["deprecated"] = Value::Bool(true);
        }
        if let Some(stream_kind) = StreamKind::from_method_kind(method.kind) {
            rendered["x-xidl-stream"] = stream_kind.extension_direct();
        }
        rendered
    }

    fn method_result_schema(&self, scope: &[String], method: &JsonRpcMethod) -> Value {
        match method.kind {
            JsonRpcMethodKind::StreamSource => method
                .stream_item
                .as_ref()
                .map(|ty| self.schema_for_type(scope, ty))
                .unwrap_or_else(|| json!({})),
            JsonRpcMethodKind::ServerStream
                if method.response_kind == JsonRpcResponseKind::SingleReturn =>
            {
                method
                    .stream_item
                    .as_ref()
                    .or_else(|| method.response_fields.first().map(|field| &field.ty))
                    .map(|ty| self.schema_for_type(scope, ty))
                    .unwrap_or_else(|| json!({}))
            }
            JsonRpcMethodKind::ServerStream | JsonRpcMethodKind::BidiStream
                if method.response_kind == JsonRpcResponseKind::Empty =>
            {
                json!({})
            }
            JsonRpcMethodKind::ClientStream
                if method.response_kind == JsonRpcResponseKind::Empty =>
            {
                json!({ "type": "null" })
            }
            _ => self.result_object_schema(scope, &method.response_fields),
        }
    }

    fn render_param(&self, module_path: &[String], field: &JsonRpcField) -> Value {
        let deprecated = OpenRpcAnnotations::deprecated_info(&field.annotations);
        let mut param = json!({
            "name": field.wire_name,
            "required": field.required,
            "schema": self.schema_for_type(module_path, &field.ty),
        });
        if let Some(description) = OpenRpcAnnotations::merge_deprecation_note(
            OpenRpcAnnotations::doc_text(&field.annotations),
            deprecated.as_ref(),
        ) {
            param["description"] = Value::String(description);
        }
        if deprecated.is_some() {
            param["deprecated"] = Value::Bool(true);
        }
        param
    }

    pub(super) fn result_object_schema(
        &self,
        module_path: &[String],
        fields: &[JsonRpcField],
    ) -> Value {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for field in fields {
            let deprecated = OpenRpcAnnotations::deprecated_info(&field.annotations);
            let field_schema = OpenRpcAnnotations::apply_doc_and_deprecation(
                self.schema_for_type(module_path, &field.ty),
                OpenRpcAnnotations::doc_text(&field.annotations),
                deprecated.as_ref(),
            );
            properties.insert(field.wire_name.clone(), field_schema);
            if field.required {
                required.push(Value::String(field.wire_name.clone()));
            }
        }

        let mut out = json!({
            "type": "object",
            "properties": properties,
        });
        if !required.is_empty() {
            out["required"] = Value::Array(required);
        }
        out
    }
}
