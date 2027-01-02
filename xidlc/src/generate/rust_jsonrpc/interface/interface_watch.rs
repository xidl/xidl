use crate::generate::rust_jsonrpc::ident::RustIdent;
use crate::generate::rust_jsonrpc::scope::TypeIndex;
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{
    JsonRpcField, JsonRpcFieldSource, JsonRpcMethod, JsonRpcWatchMethod,
};

use super::interface_model::{MethodContext, OutputField, ParamField, WatchMethodContext};
use super::interface_render::InterfaceBuilder;

impl InterfaceBuilder<'_> {
    pub(super) fn build_watch_methods(
        &self,
        methods: &mut Vec<MethodContext>,
        iface_is_dep: bool,
    ) -> Vec<WatchMethodContext> {
        let mut watches = Vec::new();

        for watch in &self.interface.watch_methods {
            let raw_name = Self::raw_watch_name(watch);
            let watch_ident = RustIdent::escape(raw_name);
            let matched = methods
                .iter()
                .find(|item| item.kind == "stream_source" && item.name == watch_ident);
            let (stream_rpc_name, doc, deprecated_attr, allow_deprecated, item_ty) = match matched {
                Some(source_method) => (
                    source_method.rpc_name.clone(),
                    source_method.doc.clone(),
                    source_method.deprecated_attr.clone(),
                    source_method.allow_deprecated,
                    source_method.stream_item_ty.clone(),
                ),
                None => {
                    let mapped_ty = self.mapper.map(&watch.item_ty);
                    let refs_dep = self
                        .index
                        .type_references_deprecated(&self.interface.module_path, &watch.item_ty);
                    let allow_dep = iface_is_dep || refs_dep;
                    methods.push(Self::fallback_stream_source(
                        &watch_ident,
                        &watch.stream_rpc_name,
                        &mapped_ty,
                        allow_dep,
                    ));
                    (
                        watch.stream_rpc_name.clone(),
                        Vec::new(),
                        None,
                        allow_dep,
                        mapped_ty,
                    )
                }
            };
            watches.push(WatchMethodContext {
                watch_name: watch_ident,
                item_ty,
                stream_rpc_name,
                doc,
                deprecated_attr,
                allow_deprecated,
            });
        }

        for method in methods.iter() {
            if method.kind == "stream_source"
                && !watches.iter().any(|item| item.watch_name == method.name)
            {
                watches.push(WatchMethodContext {
                    watch_name: method.name.clone(),
                    item_ty: method.stream_item_ty.clone(),
                    stream_rpc_name: method.rpc_name.clone(),
                    doc: method.doc.clone(),
                    deprecated_attr: method.deprecated_attr.clone(),
                    allow_deprecated: method.allow_deprecated,
                });
            }
        }

        watches
    }

    pub(super) fn build_param_field(&self, field: &JsonRpcField) -> ParamField {
        let optional = !field.required;
        let base_ty = self.mapper.map(&field.ty);
        let ty = if optional {
            format!("Option<{base_ty}>")
        } else {
            base_ty
        };
        ParamField {
            name: RustIdent::escape(&field.name),
            json_name: Self::field_wire_name(field),
            ty,
            optional,
        }
    }

    pub(super) fn build_output_field(&self, field: &JsonRpcField) -> OutputField {
        let optional = !field.required;
        let base_ty = self.mapper.map(&field.ty);
        let ty = if optional {
            format!("Option<{base_ty}>")
        } else {
            base_ty
        };
        OutputField {
            name: RustIdent::escape(&field.name),
            json_name: Self::field_wire_name(field),
            ty,
            optional,
        }
    }

    pub(super) fn method_references_deprecated(&self, method: &JsonRpcMethod) -> bool {
        let module_path = &self.interface.module_path;
        method.request_fields.iter().any(|field| {
            TypeIndex::has_deprecated(&field.annotations)
                || self
                    .index
                    .type_references_deprecated(module_path, &field.ty)
        }) || method.response_fields.iter().any(|field| {
            TypeIndex::has_deprecated(&field.annotations)
                || self
                    .index
                    .type_references_deprecated(module_path, &field.ty)
        }) || method
            .stream_item
            .as_ref()
            .is_some_and(|ty| self.index.type_references_deprecated(module_path, ty))
    }

    fn fallback_stream_source(
        watch_ident: &str,
        rpc_name: &str,
        item_ty: &str,
        allow_deprecated: bool,
    ) -> MethodContext {
        MethodContext {
            kind: "stream_source".to_string(),
            stream_mode: String::new(),
            is_oneway: false,
            name: watch_ident.to_string(),
            doc: Vec::new(),
            deprecated_attr: None,
            allow_deprecated,
            allow_too_many_args: false,
            rust_attrs: Vec::new(),
            params_fields: Vec::new(),
            params_struct: String::new(),
            ret: String::new(),
            rpc_name: rpc_name.to_string(),
            args: Vec::new(),
            response_kind: "empty".to_string(),
            response_struct: String::new(),
            response_fields: Vec::new(),
            response_single_field: String::new(),
            emit_response_struct: false,
            stream_item_ty: item_ty.to_string(),
        }
    }

    fn field_wire_name(field: &JsonRpcField) -> String {
        match field.source {
            JsonRpcFieldSource::Return => field.wire_name.clone(),
            JsonRpcFieldSource::Param => {
                hir::field_rename(&field.annotations).unwrap_or_else(|| field.wire_name.clone())
            }
        }
    }

    fn raw_watch_name(method: &JsonRpcWatchMethod) -> &str {
        if !method.watch_name.is_empty() {
            method.watch_name.as_str()
        } else {
            method
                .stream_rpc_name
                .rsplit('.')
                .next()
                .unwrap_or(method.getter_name.as_str())
        }
    }
}
