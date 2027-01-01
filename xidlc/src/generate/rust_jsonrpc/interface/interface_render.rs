use crate::error::IdlcResult;
use crate::generate::rust::util::{rust_ident, rust_passthrough_attrs_from_annotations};
use crate::generate::rust_jsonrpc::{JsonRpcRenderOutput, JsonRpcRenderer};
use xidl_parser::jsonrpc_hir::{
    JsonRpcInterface, JsonRpcMethod, JsonRpcMethodKind, JsonRpcResponseKind, JsonRpcWatchMethod,
};

use super::interface_model::{MethodContext, OutputField, ParamField, WatchMethodContext};
use super::interface_names::{params_struct_name, response_struct_name};
use super::interface_types::jsonrpc_type;

pub(super) fn render_interface_def(
    interface: &JsonRpcInterface,
    renderer: &JsonRpcRenderer,
) -> IdlcResult<JsonRpcRenderOutput> {
    let methods = interface
        .methods
        .iter()
        .map(|method| render_method(method, &interface.ident))
        .collect::<Vec<_>>();
    let watch_methods = interface
        .watch_methods
        .iter()
        .map(render_watch_method)
        .collect::<Vec<_>>();
    let unary_method_names = methods
        .iter()
        .filter(|method| method.kind == "rpc")
        .map(|method| method.rpc_name.clone())
        .collect::<Vec<_>>();
    let bidi_method_names = methods
        .iter()
        .filter(|method| matches!(method.kind.as_str(), "stream_op" | "stream_source"))
        .map(|method| method.rpc_name.clone())
        .collect::<Vec<_>>();
    let ctx = serde_json::json!({
        "ident": rust_ident(&interface.ident),
        "methods": methods,
        "unary_method_names": unary_method_names,
        "bidi_method_names": bidi_method_names,
        "watch_methods": watch_methods,
        "rust_attrs": rust_passthrough_attrs_from_annotations(&interface.annotations),
    });
    Ok(JsonRpcRenderOutput {
        source: vec![renderer.render_template("interface.rs.j2", &ctx)?],
    })
}

fn render_method(method: &JsonRpcMethod, interface_name: &str) -> MethodContext {
    let method_name = rust_ident(&method.name);
    let request_fields = method
        .request_fields
        .iter()
        .map(|field| {
            let optional = !field.required;
            let base_ty = jsonrpc_type(&field.ty);
            let ty = if optional {
                format!("Option<{base_ty}>")
            } else {
                base_ty
            };
            ParamField {
                name: rust_ident(&field.name),
                json_name: field.wire_name.clone(),
                ty,
                optional,
            }
        })
        .collect::<Vec<_>>();
    let args = request_fields
        .iter()
        .map(|field| field.name.clone())
        .collect::<Vec<_>>();
    let response_fields = method
        .response_fields
        .iter()
        .map(|field| {
            let optional = !field.required;
            let base_ty = jsonrpc_type(&field.ty);
            let ty = if optional {
                format!("Option<{base_ty}>")
            } else {
                base_ty
            };
            OutputField {
                name: rust_ident(&field.name),
                json_name: field.wire_name.clone(),
                ty,
                optional,
            }
        })
        .collect::<Vec<_>>();
    let response_kind = response_kind_name(method.response_kind).to_string();
    let response_struct = response_struct_name(interface_name, &method_name);
    let unary_ret = response_return_type(
        method.response_kind,
        &response_fields,
        interface_name,
        &method_name,
    );
    let (
        kind,
        stream_mode,
        params_fields,
        params_struct,
        ret,
        args,
        emit_response_struct,
        stream_item_ty,
    ) = match method.kind {
        JsonRpcMethodKind::Unary => (
            "rpc".to_string(),
            String::new(),
            request_fields,
            params_struct_name(interface_name, &method_name),
            unary_ret,
            args,
            method.response_kind != JsonRpcResponseKind::Empty,
            String::new(),
        ),
        JsonRpcMethodKind::ServerStream => {
            let (emit_struct, item_ty) = match method.response_kind {
                JsonRpcResponseKind::SingleReturn => (
                    false,
                    method
                        .stream_item
                        .as_ref()
                        .map(jsonrpc_type)
                        .or_else(|| response_fields.first().map(|field| field.ty.clone()))
                        .unwrap_or_else(|| "serde_json::Value".to_string()),
                ),
                JsonRpcResponseKind::SingleOutput | JsonRpcResponseKind::MultiOutput => {
                    (true, response_struct.clone())
                }
                JsonRpcResponseKind::Empty => (false, "serde_json::Value".to_string()),
            };
            (
                "stream_op".to_string(),
                "server".to_string(),
                request_fields,
                params_struct_name(interface_name, &method_name),
                String::new(),
                args,
                emit_struct,
                item_ty,
            )
        }
        JsonRpcMethodKind::ClientStream => (
            "stream_op".to_string(),
            "client".to_string(),
            Vec::new(),
            String::new(),
            unary_ret,
            Vec::new(),
            method.response_kind != JsonRpcResponseKind::Empty,
            String::new(),
        ),
        JsonRpcMethodKind::BidiStream => (
            "stream_op".to_string(),
            "bidi".to_string(),
            Vec::new(),
            String::new(),
            "()".to_string(),
            Vec::new(),
            false,
            String::new(),
        ),
        JsonRpcMethodKind::StreamSource => (
            "stream_source".to_string(),
            String::new(),
            Vec::new(),
            String::new(),
            String::new(),
            Vec::new(),
            false,
            method
                .stream_item
                .as_ref()
                .map(jsonrpc_type)
                .unwrap_or_else(|| "serde_json::Value".to_string()),
        ),
    };

    MethodContext {
        kind,
        stream_mode,
        name: method_name,
        rust_attrs: rust_passthrough_attrs_from_annotations(&method.annotations),
        params_fields,
        params_struct,
        ret,
        rpc_name: method.rpc_name.clone(),
        args,
        response_kind,
        response_struct,
        response_fields,
        response_single_field: method
            .response_fields
            .first()
            .map(|field| rust_ident(&field.name))
            .unwrap_or_default(),
        emit_response_struct,
        stream_item_ty,
    }
}

fn render_watch_method(method: &JsonRpcWatchMethod) -> WatchMethodContext {
    let watch_name = if !method.watch_name.is_empty() {
        method.watch_name.as_str()
    } else {
        method
            .stream_rpc_name
            .rsplit('.')
            .next()
            .unwrap_or(method.getter_name.as_str())
    };
    WatchMethodContext {
        watch_name: rust_ident(watch_name),
        item_ty: jsonrpc_type(&method.item_ty),
        stream_rpc_name: method.stream_rpc_name.clone(),
    }
}

fn response_kind_name(kind: JsonRpcResponseKind) -> &'static str {
    match kind {
        JsonRpcResponseKind::Empty => "empty",
        JsonRpcResponseKind::SingleReturn => "single_return",
        JsonRpcResponseKind::SingleOutput => "single_output",
        JsonRpcResponseKind::MultiOutput => "multi",
    }
}

fn response_return_type(
    kind: JsonRpcResponseKind,
    fields: &[OutputField],
    interface_name: &str,
    method_name: &str,
) -> String {
    match kind {
        JsonRpcResponseKind::Empty => "()".to_string(),
        JsonRpcResponseKind::SingleReturn | JsonRpcResponseKind::SingleOutput => fields
            .first()
            .map(|field| field.ty.clone())
            .unwrap_or_else(|| "()".to_string()),
        JsonRpcResponseKind::MultiOutput => response_struct_name(interface_name, method_name),
    }
}
