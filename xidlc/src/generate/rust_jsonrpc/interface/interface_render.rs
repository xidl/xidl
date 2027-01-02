use crate::error::IdlcResult;
use crate::generate::rust::util::{rust_deprecated_attr, rust_passthrough_attrs_from_annotations};
use crate::generate::rust_jsonrpc::ident::RustIdent;
use crate::generate::rust_jsonrpc::scope::{JsonRpcTypeScope, TypeIndex};
use crate::generate::rust_jsonrpc::{JsonRpcRenderOutput, JsonRpcRenderer};
use crate::generate::utils::doc_lines_from_annotations;
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{
    JsonRpcInterface, JsonRpcMethod, JsonRpcMethodKind, JsonRpcResponseKind,
};

use super::interface_model::{InterfaceContext, MethodContext, OutputField};
use super::interface_names::WrapperNames;
use super::interface_types::JsonRpcTypeMapper;

const JSON_VAL: &str = "serde_json::Value";

/// Builds [`InterfaceContext`] models and renders JSON-RPC interface templates.
pub(crate) struct InterfaceBuilder<'a> {
    pub(super) renderer: &'a JsonRpcRenderer,
    pub(super) index: &'a TypeIndex,
    pub(super) interface: &'a JsonRpcInterface,
    pub(super) mapper: JsonRpcTypeMapper<'a>,
}

impl<'a> InterfaceBuilder<'a> {
    /// Creates an interface builder for `interface` backed by `renderer` and `index`.
    pub(crate) fn new(
        renderer: &'a JsonRpcRenderer,
        index: &'a TypeIndex,
        interface: &'a JsonRpcInterface,
    ) -> Self {
        let scope = JsonRpcTypeScope::new(index, &interface.module_path);
        Self {
            renderer,
            index,
            interface,
            mapper: JsonRpcTypeMapper::new(scope),
        }
    }

    /// Renders `self.interface` into Rust trait, server, and client blocks.
    pub(crate) fn render(&self, parent_deprecated: bool) -> IdlcResult<JsonRpcRenderOutput> {
        let iface_dep_attr = rust_deprecated_attr(&[&self.interface.annotations])?;
        let iface_is_dep = parent_deprecated || iface_dep_attr.is_some();

        let mut methods = Vec::with_capacity(self.interface.methods.len());
        for method in &self.interface.methods {
            methods.push(self.build_method(method, iface_is_dep)?);
        }

        let watch_methods = self.build_watch_methods(&mut methods, iface_is_dep);
        let any_method_dep = methods.iter().any(|item| item.allow_deprecated);
        let allow_deprecated = iface_is_dep || any_method_dep;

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

        let ctx = InterfaceContext {
            ident: RustIdent::escape(&self.interface.ident),
            ident_stem: RustIdent::stem(&self.interface.ident).to_string(),
            doc: doc_lines_from_annotations(&self.interface.annotations),
            deprecated_attr: iface_dep_attr,
            allow_deprecated,
            allow_non_camel: RustIdent::needs_camel_allow(&self.interface.ident),
            rust_attrs: rust_passthrough_attrs_from_annotations(&self.interface.annotations),
            methods,
            unary_method_names,
            bidi_method_names,
            watch_methods,
            enable_client: self.renderer.enable_client(),
            enable_server: self.renderer.enable_server(),
        };
        Ok(JsonRpcRenderOutput {
            source: vec![self.renderer.render_template("interface.rs.j2", &ctx)?],
        })
    }

    fn build_method(
        &self,
        method: &JsonRpcMethod,
        iface_is_dep: bool,
    ) -> IdlcResult<MethodContext> {
        let method_name = RustIdent::escape(&method.name);
        let deprecated_attr = rust_deprecated_attr(&[&method.annotations])?;
        let refs_dep = self.method_references_deprecated(method);
        let allow_deprecated = iface_is_dep || deprecated_attr.is_some() || refs_dep;

        let request_fields = method
            .request_fields
            .iter()
            .map(|field| self.build_param_field(field))
            .collect::<Vec<_>>();
        let args = request_fields
            .iter()
            .map(|field| field.name.clone())
            .collect::<Vec<_>>();
        let response_fields = method
            .response_fields
            .iter()
            .map(|field| self.build_output_field(field))
            .collect::<Vec<_>>();

        let is_oneway =
            method.kind == JsonRpcMethodKind::Unary && Self::is_oneway(&method.annotations);
        let effective_resp_kind = if is_oneway {
            JsonRpcResponseKind::Empty
        } else {
            method.response_kind
        };
        let response_kind = Self::response_kind_name(effective_resp_kind).to_string();
        let response_struct = WrapperNames::response_struct(&self.interface.ident, &method.name);
        let unary_ret =
            Self::response_return_type(effective_resp_kind, &response_fields, &response_struct);
        let rpc_name = WrapperNames::rpc_method_name(self.index, self.interface, method);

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
                WrapperNames::params_struct(&self.interface.ident, &method.name),
                unary_ret,
                args,
                !is_oneway && effective_resp_kind != JsonRpcResponseKind::Empty,
                String::new(),
            ),
            JsonRpcMethodKind::ServerStream => {
                let (emit_struct, item_ty) = match method.response_kind {
                    JsonRpcResponseKind::SingleReturn => (
                        false,
                        method
                            .stream_item
                            .as_ref()
                            .map(|ty| self.mapper.map(ty))
                            .or_else(|| response_fields.first().map(|field| field.ty.clone()))
                            .unwrap_or_else(|| JSON_VAL.to_string()),
                    ),
                    JsonRpcResponseKind::SingleOutput | JsonRpcResponseKind::MultiOutput => {
                        (true, response_struct.clone())
                    }
                    JsonRpcResponseKind::Empty => (false, JSON_VAL.to_string()),
                };
                (
                    "stream_op".to_string(),
                    "server".to_string(),
                    request_fields,
                    WrapperNames::params_struct(&self.interface.ident, &method.name),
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
                    .map(|ty| self.mapper.map(ty))
                    .unwrap_or_else(|| JSON_VAL.to_string()),
            ),
        };

        let allow_too_many_args = params_fields.len() > 7;
        Ok(MethodContext {
            kind,
            stream_mode,
            is_oneway,
            name: method_name,
            doc: doc_lines_from_annotations(&method.annotations),
            deprecated_attr,
            allow_deprecated,
            allow_too_many_args,
            rust_attrs: rust_passthrough_attrs_from_annotations(&method.annotations),
            params_fields,
            params_struct,
            ret,
            rpc_name,
            args,
            response_kind,
            response_struct,
            response_fields,
            response_single_field: method
                .response_fields
                .first()
                .map(|field| RustIdent::escape(&field.name))
                .unwrap_or_default(),
            emit_response_struct,
            stream_item_ty,
        })
    }

    fn is_oneway(annotations: &[hir::Annotation]) -> bool {
        annotations.iter().any(|ann| match ann {
            hir::Annotation::Oneway { value } => !value
                .as_deref()
                .is_some_and(|raw| raw.trim().eq_ignore_ascii_case("false")),
            _ => hir::annotation_name(ann).is_some_and(|name| {
                (name.eq_ignore_ascii_case("oneway") || name.eq_ignore_ascii_case("notification"))
                    && !hir::annotation_params(ann).is_some_and(|params| {
                        hir::normalize_annotation_params(params)
                            .get("value")
                            .is_some_and(|val| val.trim().eq_ignore_ascii_case("false"))
                    })
            }),
        })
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
        response_struct: &str,
    ) -> String {
        match kind {
            JsonRpcResponseKind::Empty => "()".to_string(),
            JsonRpcResponseKind::SingleReturn | JsonRpcResponseKind::SingleOutput => fields
                .first()
                .map(|field| field.ty.clone())
                .unwrap_or_else(|| "()".to_string()),
            JsonRpcResponseKind::MultiOutput => response_struct.to_string(),
        }
    }
}
