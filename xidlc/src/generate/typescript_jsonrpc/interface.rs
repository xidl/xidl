use convert_case::{Case, Casing};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{
    JsonRpcField, JsonRpcInterface, JsonRpcMethod, JsonRpcMethodKind, JsonRpcResponseKind,
    JsonRpcWatchMethod,
};

use crate::error::IdlcResult;
use crate::generate::typescript::definition::annotations::ts_doc_lines;
use crate::generate::typescript::definition::names::{ts_ident, ts_prop_name};

use super::context::{
    InterfaceContext, MethodContext, MethodOutputContext, MethodParamContext, RenderFlags,
    RpcTsType, RpcTsTypeExt,
};
use super::exceptions::ExceptionCatalog;
use super::scope::TypeScope;

/// Root-import usage flags accumulated while building TypeScript render contexts.
#[derive(Default)]
pub(super) struct RootImportUsage {
    pub(super) type_import: bool,
    pub(super) value_import: bool,
}

struct StreamOutputQuery<'a> {
    method: &'a JsonRpcMethod,
    module_path: &'a [String],
    response_fields: &'a [MethodOutputContext],
    response_struct: &'a str,
}

/// Assembles [`InterfaceContext`] and [`MethodContext`] models for one JSON-RPC interface.
pub(super) struct InterfaceBuilder<'a> {
    pub(super) scope: &'a TypeScope,
    pub(super) exceptions: &'a ExceptionCatalog,
    pub(super) flags: RenderFlags,
}

impl InterfaceBuilder<'_> {
    /// Builds an [`InterfaceContext`] for `interface` and its nested declarations.
    pub(super) fn build(
        &self,
        interface: &JsonRpcInterface,
        nested_blocks: Vec<String>,
        roots: &mut RootImportUsage,
    ) -> IdlcResult<InterfaceContext> {
        let mut methods = Vec::with_capacity(interface.methods.len());
        for method in &interface.methods {
            methods.push(self.build_method(interface, method, roots)?);
        }
        for watch in &interface.watch_methods {
            let watch_ident = Self::watch_method_ident(watch);
            if !methods.iter().any(|item| item.name == watch_ident) {
                methods.push(self.build_watch_fallback(watch, &interface.module_path, roots));
            }
        }
        let unary_method_names = methods
            .iter()
            .filter(|method| method.kind == "rpc")
            .map(|method| method.rpc_name.clone())
            .collect::<Vec<_>>();
        let stream_method_names = methods
            .iter()
            .filter(|method| method.kind != "rpc")
            .map(|method| method.rpc_name.clone())
            .collect::<Vec<_>>();
        Ok(InterfaceContext {
            ident: ts_ident(&interface.ident),
            doc: ts_doc_lines(&interface.annotations)?,
            nested_blocks,
            methods,
            unary_method_names,
            stream_method_names,
            enable_client: self.flags.enable_client,
            enable_server: self.flags.enable_server,
        })
    }

    fn build_method(
        &self,
        interface: &JsonRpcInterface,
        method: &JsonRpcMethod,
        roots: &mut RootImportUsage,
    ) -> IdlcResult<MethodContext> {
        let method_ident = ts_ident(&method.name);
        let params_fields =
            self.build_params(&method.request_fields, &interface.module_path, roots);
        let required_wire_names = params_fields
            .iter()
            .filter(|field| !field.optional)
            .map(|field| field.wire_name.clone())
            .collect::<Vec<_>>();
        let nullable_wire_names = method
            .request_fields
            .iter()
            .filter(|f| {
                matches!(
                    f.ty,
                    hir::TypeSpec::AnyType
                        | hir::TypeSpec::ObjectType
                        | hir::TypeSpec::ValueBaseType
                )
            })
            .map(|f| f.wire_name.clone())
            .collect::<Vec<_>>();
        let response_fields =
            self.build_outputs(&method.response_fields, &interface.module_path, roots);
        let params_struct = Self::wrapper_name(&interface.ident, &method.name, "Params");
        let response_struct = Self::wrapper_name(&interface.ident, &method.name, "Result");
        let response_kind = Self::response_kind_name(method.response_kind).to_string();
        let response_single_wire_name = method
            .response_fields
            .first()
            .map(|field| field.wire_name.clone())
            .unwrap_or_default();
        let response_single_optional = method
            .response_fields
            .first()
            .is_some_and(|field| !field.required);
        let is_oneway =
            method.kind == JsonRpcMethodKind::Unary && Self::is_oneway(&method.annotations);
        let ret_ty = if is_oneway {
            RpcTsType::void_ty()
        } else {
            Self::unary_return_type(method.response_kind, &response_fields, &response_struct)
        };
        let stream_in_ty = if params_fields.is_empty() {
            RpcTsType::unknown()
        } else {
            RpcTsType::named(params_struct.clone())
        };
        let stream_out_ty = self.stream_output_type(
            StreamOutputQuery {
                method,
                module_path: &interface.module_path,
                response_fields: &response_fields,
                response_struct: &response_struct,
            },
            roots,
        );
        let kind = Self::method_kind_name(method.kind).to_string();
        let emit_params_struct = !params_fields.is_empty();
        let emit_response_struct = Self::should_emit_response_struct(method, is_oneway);
        let key = (
            interface.module_path.clone(),
            interface.ident.clone(),
            method.name.clone(),
        );
        let raises_decoders =
            self.exceptions
                .decoders_for(self.scope, &key, &mut roots.value_import);

        Ok(MethodContext {
            kind,
            is_oneway,
            name: method_ident,
            rpc_name: method.rpc_name.clone(),
            doc: ts_doc_lines(&method.annotations)?,
            params_struct,
            emit_params_struct,
            params_fields,
            required_wire_names,
            nullable_wire_names,
            response_kind,
            response_struct,
            emit_response_struct,
            response_fields,
            response_single_wire_name,
            response_single_optional,
            ret_ty,
            stream_in_ty,
            stream_out_ty,
            raises_decoders,
        })
    }

    fn build_watch_fallback(
        &self,
        watch: &JsonRpcWatchMethod,
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> MethodContext {
        let item_ty = self
            .scope
            .ts_type(&watch.item_ty, module_path, &mut roots.type_import);
        MethodContext {
            kind: "stream_source".to_string(),
            is_oneway: false,
            name: Self::watch_method_ident(watch),
            rpc_name: watch.stream_rpc_name.clone(),
            doc: Vec::new(),
            params_struct: String::new(),
            emit_params_struct: false,
            params_fields: Vec::new(),
            required_wire_names: Vec::new(),
            nullable_wire_names: Vec::new(),
            response_kind: "empty".to_string(),
            response_struct: String::new(),
            emit_response_struct: false,
            response_fields: Vec::new(),
            response_single_wire_name: String::new(),
            response_single_optional: false,
            ret_ty: RpcTsType::void_ty(),
            stream_in_ty: RpcTsType::unknown(),
            stream_out_ty: RpcTsType::base(item_ty),
            raises_decoders: Vec::new(),
        }
    }

    fn build_params(
        &self,
        fields: &[JsonRpcField],
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> Vec<MethodParamContext> {
        let mut params = fields
            .iter()
            .map(|field| MethodParamContext {
                ident: ts_ident(&field.name),
                prop: ts_prop_name(&field.wire_name),
                wire_name: field.wire_name.clone(),
                ty: self
                    .scope
                    .ts_type(&field.ty, module_path, &mut roots.type_import),
                optional: !field.required,
                trailing_optional: false,
            })
            .collect::<Vec<_>>();
        for idx in 0..params.len() {
            let all_rest_optional = params[idx + 1..].iter().all(|next| next.optional);
            params[idx].trailing_optional = params[idx].optional && all_rest_optional;
        }
        params
    }

    fn build_outputs(
        &self,
        fields: &[JsonRpcField],
        module_path: &[String],
        roots: &mut RootImportUsage,
    ) -> Vec<MethodOutputContext> {
        fields
            .iter()
            .map(|field| MethodOutputContext {
                prop: ts_prop_name(&field.wire_name),
                wire_name: field.wire_name.clone(),
                ty: self
                    .scope
                    .ts_type(&field.ty, module_path, &mut roots.type_import),
                optional: !field.required,
            })
            .collect()
    }

    fn stream_output_type(
        &self,
        query: StreamOutputQuery<'_>,
        roots: &mut RootImportUsage,
    ) -> RpcTsType {
        let StreamOutputQuery {
            method,
            module_path,
            response_fields,
            response_struct,
        } = query;
        match method.kind {
            JsonRpcMethodKind::StreamSource => method
                .stream_item
                .as_ref()
                .map(|ty| {
                    RpcTsType::base(self.scope.ts_type(ty, module_path, &mut roots.type_import))
                })
                .unwrap_or_else(RpcTsType::unknown),
            JsonRpcMethodKind::ServerStream => match method.response_kind {
                JsonRpcResponseKind::SingleReturn => method
                    .stream_item
                    .as_ref()
                    .map(|ty| {
                        RpcTsType::base(self.scope.ts_type(ty, module_path, &mut roots.type_import))
                    })
                    .or_else(|| {
                        response_fields
                            .first()
                            .map(|field| RpcTsType::base(field.ty.clone()))
                    })
                    .unwrap_or_else(RpcTsType::unknown),
                JsonRpcResponseKind::SingleOutput | JsonRpcResponseKind::MultiOutput => {
                    RpcTsType::named(response_struct.to_string())
                }
                JsonRpcResponseKind::Empty => RpcTsType::unknown(),
            },
            JsonRpcMethodKind::BidiStream => match method.response_kind {
                JsonRpcResponseKind::Empty => RpcTsType::unknown(),
                JsonRpcResponseKind::SingleReturn => response_fields
                    .first()
                    .map(|field| RpcTsType::base(field.ty.clone()))
                    .unwrap_or_else(RpcTsType::unknown),
                JsonRpcResponseKind::SingleOutput | JsonRpcResponseKind::MultiOutput => {
                    RpcTsType::named(response_struct.to_string())
                }
            },
            JsonRpcMethodKind::Unary | JsonRpcMethodKind::ClientStream => RpcTsType::void_ty(),
        }
    }

    fn unary_return_type(
        kind: JsonRpcResponseKind,
        response_fields: &[MethodOutputContext],
        response_struct: &str,
    ) -> RpcTsType {
        match kind {
            JsonRpcResponseKind::Empty => RpcTsType::void_ty(),
            JsonRpcResponseKind::SingleReturn | JsonRpcResponseKind::SingleOutput => {
                response_fields
                    .first()
                    .map(|field| {
                        let base = RpcTsType::base(field.ty.clone());
                        if field.optional {
                            RpcTsType::Ext(RpcTsTypeExt::Optional(Box::new(base)))
                        } else {
                            base
                        }
                    })
                    .unwrap_or_else(RpcTsType::void_ty)
            }
            JsonRpcResponseKind::MultiOutput => RpcTsType::named(response_struct.to_string()),
        }
    }

    fn should_emit_response_struct(method: &JsonRpcMethod, is_oneway: bool) -> bool {
        if is_oneway || method.response_kind == JsonRpcResponseKind::Empty {
            return false;
        }
        match method.kind {
            JsonRpcMethodKind::Unary | JsonRpcMethodKind::ClientStream => true,
            JsonRpcMethodKind::ServerStream => {
                method.response_kind != JsonRpcResponseKind::SingleReturn
            }
            JsonRpcMethodKind::BidiStream => true,
            JsonRpcMethodKind::StreamSource => false,
        }
    }

    fn method_kind_name(kind: JsonRpcMethodKind) -> &'static str {
        match kind {
            JsonRpcMethodKind::Unary => "rpc",
            JsonRpcMethodKind::ServerStream => "server_stream",
            JsonRpcMethodKind::ClientStream => "client_stream",
            JsonRpcMethodKind::BidiStream => "bidi_stream",
            JsonRpcMethodKind::StreamSource => "stream_source",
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

    fn wrapper_name(interface_name: &str, method_name: &str, suffix: &str) -> String {
        let clean_iface = interface_name.trim_start_matches('_');
        let clean_method = method_name.trim_start_matches('_');
        format!(
            "{}{}{suffix}",
            clean_iface.to_case(Case::Pascal),
            clean_method.to_case(Case::Pascal)
        )
    }

    fn is_oneway(annotations: &[hir::Annotation]) -> bool {
        annotations.iter().any(|ann| match ann {
            hir::Annotation::Oneway { value } => !value
                .as_deref()
                .is_some_and(|raw| raw.trim().eq_ignore_ascii_case("false")),
            _ => hir::annotation_name(ann).is_some_and(|name| name.eq_ignore_ascii_case("oneway")),
        })
    }

    fn watch_method_ident(watch: &JsonRpcWatchMethod) -> String {
        let raw = if !watch.watch_name.is_empty() {
            watch.watch_name.as_str()
        } else {
            watch
                .stream_rpc_name
                .rsplit('.')
                .next()
                .unwrap_or(watch.getter_name.as_str())
        };
        ts_ident(raw)
    }
}
