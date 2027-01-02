//! Projects [`JsonRpcInterface`] and [`JsonRpcMethod`] nodes into Go template views.

use std::collections::BTreeSet;

use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{
    JsonRpcField, JsonRpcFieldSource, JsonRpcInterface, JsonRpcMethod, JsonRpcMethodKind,
    JsonRpcResponseKind, JsonRpcWatchMethod,
};

use super::context::GoJsonRpcContext;
use super::model::{FieldView, InterfaceView, MethodView, WatchView};
use super::names::GoIdentSanitizer;
use crate::generate::go::{GoNames, GoScope};
use crate::generate::utils::doc_lines_from_annotations;

/// Builds [`InterfaceView`] models from projected JSON-RPC HIR interfaces.
pub(crate) struct InterfaceModelBuilder<'a> {
    ctx: &'a GoJsonRpcContext,
}

impl<'a> InterfaceModelBuilder<'a> {
    /// Creates a builder backed by `ctx`.
    pub(crate) fn new(ctx: &'a GoJsonRpcContext) -> Self {
        Self { ctx }
    }

    /// Projects one [`JsonRpcInterface`] into its Go template representation.
    pub(crate) fn build(&self, interface: &JsonRpcInterface) -> InterfaceView {
        let go_name = GoNames::export_name(&interface.module_path, &interface.ident);
        let mut iface_scope = interface.module_path.clone();
        iface_scope.push(interface.ident.clone());
        let scope = self.ctx.scope(&iface_scope);

        let mut used_methods = BTreeSet::new();
        let method_builder = MethodModelBuilder {
            ctx: self.ctx,
            interface,
            interface_go_name: &go_name,
            scope,
        };
        let methods: Vec<MethodView> = interface
            .methods
            .iter()
            .map(|method| method_builder.build(method, &mut used_methods))
            .collect();

        let extra_watches = interface
            .watch_methods
            .iter()
            .filter_map(|watch| Self::build_extra_watch(watch, scope, &mut used_methods))
            .collect();

        let unary_rpc_names = methods
            .iter()
            .filter(|m| matches!(m.kind, "unary" | "oneway"))
            .map(|m| m.rpc_name.clone())
            .collect();
        let stream_rpc_names = methods
            .iter()
            .filter(|m| !matches!(m.kind, "unary" | "oneway"))
            .map(|m| m.rpc_name.clone())
            .collect();
        let has_rpc_method = methods.iter().any(|m| m.go_name == "RPC");
        let has_close_method = methods.iter().any(|m| m.go_name == "Close");

        InterfaceView {
            go_name,
            doc_lines: doc_lines_from_annotations(&interface.annotations),
            methods,
            extra_watches,
            unary_rpc_names,
            stream_rpc_names,
            has_rpc_method,
            has_close_method,
        }
    }

    fn build_extra_watch(
        watch: &JsonRpcWatchMethod,
        scope: GoScope<'_>,
        used_methods: &mut BTreeSet<String>,
    ) -> Option<WatchView> {
        let raw_name = if !watch.watch_name.is_empty() {
            watch.watch_name.as_str()
        } else {
            watch
                .stream_rpc_name
                .rsplit('.')
                .next()
                .unwrap_or(watch.getter_name.as_str())
        };
        let go_name = GoIdentSanitizer::exported_method(raw_name);
        if !used_methods.insert(go_name.clone()) {
            return None;
        }
        Some(WatchView {
            go_name,
            item_ty: scope.type_ref(&watch.item_ty),
            stream_rpc_name: watch.stream_rpc_name.clone(),
        })
    }
}

struct MethodShape<'a> {
    method: &'a JsonRpcMethod,
    params_struct: &'a str,
    result_struct: &'a str,
    result_fields: &'a [FieldView],
}

struct MethodClassification {
    kind: &'static str,
    emit_params: bool,
    emit_result: bool,
    stream_in_ty: String,
    stream_out_ty: String,
}

struct MethodModelBuilder<'a> {
    ctx: &'a GoJsonRpcContext,
    interface: &'a JsonRpcInterface,
    interface_go_name: &'a str,
    scope: GoScope<'a>,
}

impl MethodModelBuilder<'_> {
    fn build(&self, method: &JsonRpcMethod, used_methods: &mut BTreeSet<String>) -> MethodView {
        let base_go_name = GoIdentSanitizer::exported_method(&method.name);
        let go_name = GoIdentSanitizer::dedup(&base_go_name, used_methods);
        let struct_prefix = format!("{}{}", self.interface_go_name, go_name);
        let params_struct = format!("{struct_prefix}Params");
        let result_struct = format!("{struct_prefix}Result");

        let params_fields = self.build_fields(&method.request_fields, false);
        let result_fields = self.build_fields(&method.response_fields, true);

        let mut required_non_null_params = Vec::new();
        let mut required_present_params = Vec::new();
        for field in &method.request_fields {
            if field.required {
                if Self::is_any_type(&field.ty) {
                    required_present_params.push(field.wire_name.clone());
                } else {
                    required_non_null_params.push(field.wire_name.clone());
                }
            }
        }

        let response_kind = Self::response_kind_str(method.response_kind);
        let single_result_field = result_fields
            .first()
            .map(|f| f.field_name.clone())
            .unwrap_or_default();
        let single_result_wire_name = method
            .response_fields
            .first()
            .map(|f| f.wire_name.clone())
            .unwrap_or_default();
        let return_ty =
            self.unary_return_type(method.response_kind, &result_fields, &result_struct);
        let client_stream_ret_ty = if return_ty.is_empty() {
            "struct{}".to_string()
        } else {
            return_ty.clone()
        };

        let classified = self.classify_method(&MethodShape {
            method,
            params_struct: &params_struct,
            result_struct: &result_struct,
            result_fields: &result_fields,
        });

        let lookup_key = (
            self.interface.module_path.clone(),
            self.interface.ident.clone(),
            method.name.clone(),
        );
        let exceptions = self.ctx.resolve_exceptions(&lookup_key);

        MethodView {
            doc_lines: doc_lines_from_annotations(&method.annotations),
            go_name,
            rpc_name: method.rpc_name.clone(),
            struct_prefix,
            kind: classified.kind,
            params_struct,
            emit_params_struct: classified.emit_params,
            params_fields,
            required_non_null_params,
            required_present_params,
            result_struct,
            emit_result_struct: classified.emit_result,
            result_fields,
            response_kind,
            single_result_field,
            single_result_wire_name,
            return_ty,
            client_stream_ret_ty,
            stream_in_ty: classified.stream_in_ty,
            stream_out_ty: classified.stream_out_ty,
            exceptions,
        }
    }

    fn classify_method(&self, shape: &MethodShape<'_>) -> MethodClassification {
        let raw_json = "json.RawMessage".to_string();
        let method = shape.method;
        match method.kind {
            JsonRpcMethodKind::Unary => {
                let oneway = Self::is_oneway(method);
                MethodClassification {
                    kind: if oneway { "oneway" } else { "unary" },
                    emit_params: true,
                    emit_result: !oneway && method.response_kind != JsonRpcResponseKind::Empty,
                    stream_in_ty: String::new(),
                    stream_out_ty: String::new(),
                }
            }
            JsonRpcMethodKind::ServerStream => {
                let (emit_result, stream_out_ty) = self.server_stream_output(shape);
                MethodClassification {
                    kind: "server_stream",
                    emit_params: true,
                    emit_result,
                    stream_in_ty: String::new(),
                    stream_out_ty,
                }
            }
            JsonRpcMethodKind::ClientStream => {
                let has_in = !method.request_fields.is_empty();
                let stream_in_ty = if has_in {
                    shape.params_struct.to_string()
                } else {
                    raw_json
                };
                MethodClassification {
                    kind: "client_stream",
                    emit_params: has_in,
                    emit_result: method.response_kind != JsonRpcResponseKind::Empty,
                    stream_in_ty,
                    stream_out_ty: String::new(),
                }
            }
            JsonRpcMethodKind::BidiStream => {
                let has_in = !method.request_fields.is_empty();
                let stream_in_ty = if has_in {
                    shape.params_struct.to_string()
                } else {
                    raw_json
                };
                let (_, stream_out_ty) = self.server_stream_output(shape);
                let emit_result = method.response_kind != JsonRpcResponseKind::Empty;
                MethodClassification {
                    kind: "bidi_stream",
                    emit_params: has_in,
                    emit_result,
                    stream_in_ty,
                    stream_out_ty,
                }
            }
            JsonRpcMethodKind::StreamSource => {
                let stream_out_ty = method
                    .stream_item
                    .as_ref()
                    .map(|ty| self.scope.type_ref(ty))
                    .unwrap_or(raw_json);
                MethodClassification {
                    kind: "stream_source",
                    emit_params: false,
                    emit_result: false,
                    stream_in_ty: String::new(),
                    stream_out_ty,
                }
            }
        }
    }

    fn server_stream_output(&self, shape: &MethodShape<'_>) -> (bool, String) {
        let method = shape.method;
        match method.response_kind {
            JsonRpcResponseKind::SingleReturn => {
                let ty = method
                    .stream_item
                    .as_ref()
                    .map(|spec| self.scope.type_ref(spec))
                    .or_else(|| shape.result_fields.first().map(|f| f.go_type.clone()))
                    .unwrap_or_else(|| "json.RawMessage".to_string());
                (false, ty)
            }
            JsonRpcResponseKind::SingleOutput | JsonRpcResponseKind::MultiOutput => {
                (true, shape.result_struct.to_string())
            }
            JsonRpcResponseKind::Empty => (false, "json.RawMessage".to_string()),
        }
    }

    fn unary_return_type(
        &self,
        kind: JsonRpcResponseKind,
        result_fields: &[FieldView],
        result_struct: &str,
    ) -> String {
        match kind {
            JsonRpcResponseKind::Empty => String::new(),
            JsonRpcResponseKind::SingleReturn | JsonRpcResponseKind::SingleOutput => result_fields
                .first()
                .map(|f| f.go_type.clone())
                .unwrap_or_default(),
            JsonRpcResponseKind::MultiOutput => format!("*{result_struct}"),
        }
    }

    fn build_fields(&self, fields: &[JsonRpcField], is_result: bool) -> Vec<FieldView> {
        let mut used_fields = BTreeSet::new();
        let mut used_args = BTreeSet::new();
        let mut out = Vec::with_capacity(fields.len());
        for field in fields {
            let base_field = if is_result && field.source == JsonRpcFieldSource::Return {
                "Return".to_string()
            } else {
                GoNames::field_name(&field.name)
            };
            let field_name = GoIdentSanitizer::dedup(&base_field, &mut used_fields);
            let base_arg = GoIdentSanitizer::param_arg(&field.name);
            let arg_name = GoIdentSanitizer::dedup(&base_arg, &mut used_args);
            let base_ty = self.scope.type_ref(&field.ty);
            let optional = !field.required;
            let go_type = if optional && !base_ty.starts_with('*') {
                format!("*{base_ty}")
            } else {
                base_ty
            };
            let tag = if optional {
                format!("{},omitempty", field.wire_name)
            } else {
                field.wire_name.clone()
            };
            out.push(FieldView {
                doc_lines: doc_lines_from_annotations(&field.annotations),
                field_name,
                arg_name,
                go_type,
                json_tag: tag.clone(),
                xjson_tag: tag,
            });
        }
        out
    }

    fn is_oneway(method: &JsonRpcMethod) -> bool {
        method.kind == JsonRpcMethodKind::Unary
            && method.response_kind == JsonRpcResponseKind::Empty
            && method.annotations.iter().any(|ann| match ann {
                hir::Annotation::Oneway { value } => !value
                    .as_deref()
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("false")),
                _ => hir::annotation_name(ann)
                    .is_some_and(|name| name.eq_ignore_ascii_case("oneway")),
            })
    }

    fn is_any_type(ty: &hir::TypeSpec) -> bool {
        matches!(
            ty,
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType
        )
    }

    fn response_kind_str(kind: JsonRpcResponseKind) -> &'static str {
        match kind {
            JsonRpcResponseKind::Empty => "empty",
            JsonRpcResponseKind::SingleReturn => "single_return",
            JsonRpcResponseKind::SingleOutput => "single_output",
            JsonRpcResponseKind::MultiOutput => "multi",
        }
    }
}
