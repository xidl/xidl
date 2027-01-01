use serde_json::{Map, Value, json};
use xidl_parser::jsonrpc_hir::{
    JsonRpcField, JsonRpcMethod, JsonRpcMethodKind, JsonRpcResponseKind,
};

use super::annotations::{StreamKind, doc_text, stream_extension_direct};
use super::context::OpenRpcContext;

impl OpenRpcContext {
    pub(super) fn render_method(&self, module_path: &[String], method: &JsonRpcMethod) -> Value {
        let params = method
            .request_fields
            .iter()
            .map(|field| self.render_param(module_path, field))
            .collect::<Vec<_>>();
        let result_schema = match method.kind {
            JsonRpcMethodKind::StreamSource => method
                .stream_item
                .as_ref()
                .map(|ty| self.schema_for_type(module_path, ty))
                .unwrap_or_else(|| json!({})),
            JsonRpcMethodKind::ServerStream
                if method.response_kind == JsonRpcResponseKind::SingleReturn =>
            {
                method
                    .stream_item
                    .as_ref()
                    .or_else(|| method.response_fields.first().map(|field| &field.ty))
                    .map(|ty| self.schema_for_type(module_path, ty))
                    .unwrap_or_else(|| json!({}))
            }
            JsonRpcMethodKind::ServerStream
                if method.response_kind == JsonRpcResponseKind::Empty =>
            {
                json!({})
            }
            _ => self.result_object_schema(module_path, &method.response_fields),
        };
        let mut rendered = json!({
            "name": method.rpc_name,
            "paramStructure": "by-name",
            "params": params,
            "result": {
                "name": "result",
                "schema": result_schema,
            },
        });
        if let Some(description) = doc_text(&method.annotations) {
            rendered["description"] = Value::String(description);
        }
        if let Some(extension) = stream_extension(method.kind) {
            rendered["x-xidl-stream"] = extension;
        }
        rendered
    }

    fn render_param(&self, module_path: &[String], field: &JsonRpcField) -> Value {
        let mut param = json!({
            "name": field.wire_name,
            "required": field.required,
            "schema": self.schema_for_type(module_path, &field.ty),
        });
        if let Some(description) = doc_text(&field.annotations) {
            param["description"] = Value::String(description);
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
            properties.insert(
                field.wire_name.clone(),
                self.schema_for_type(module_path, &field.ty),
            );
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

fn stream_extension(kind: JsonRpcMethodKind) -> Option<Value> {
    let stream_kind = match kind {
        JsonRpcMethodKind::Unary => return None,
        JsonRpcMethodKind::ServerStream | JsonRpcMethodKind::StreamSource => StreamKind::Server,
        JsonRpcMethodKind::ClientStream => StreamKind::Client,
        JsonRpcMethodKind::BidiStream => StreamKind::Bidi,
    };
    Some(stream_extension_direct(stream_kind))
}
