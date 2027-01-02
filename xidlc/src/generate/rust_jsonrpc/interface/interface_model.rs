use serde::Serialize;

#[derive(Serialize)]
pub(super) struct ParamField {
    pub(super) name: String,
    pub(super) json_name: String,
    pub(super) ty: String,
    pub(super) optional: bool,
}

#[derive(Serialize)]
pub(super) struct OutputField {
    pub(super) name: String,
    pub(super) json_name: String,
    pub(super) ty: String,
    pub(super) optional: bool,
}

#[derive(Serialize)]
pub(super) struct MethodContext {
    pub(super) kind: String,
    pub(super) stream_mode: String,
    pub(super) is_oneway: bool,
    pub(super) name: String,
    pub(super) doc: Vec<String>,
    pub(super) deprecated_attr: Option<String>,
    pub(super) allow_deprecated: bool,
    pub(super) allow_too_many_args: bool,
    pub(super) rust_attrs: Vec<String>,
    pub(super) params_fields: Vec<ParamField>,
    pub(super) params_struct: String,
    pub(super) ret: String,
    pub(super) rpc_name: String,
    pub(super) args: Vec<String>,
    pub(super) response_kind: String,
    pub(super) response_struct: String,
    pub(super) response_fields: Vec<OutputField>,
    pub(super) response_single_field: String,
    pub(super) emit_response_struct: bool,
    pub(super) stream_item_ty: String,
}

#[derive(Serialize)]
pub(super) struct WatchMethodContext {
    pub(super) watch_name: String,
    pub(super) item_ty: String,
    pub(super) stream_rpc_name: String,
    pub(super) doc: Vec<String>,
    pub(super) deprecated_attr: Option<String>,
    pub(super) allow_deprecated: bool,
}

#[derive(Serialize)]
pub(super) struct InterfaceContext {
    pub(super) ident: String,
    pub(super) ident_stem: String,
    pub(super) doc: Vec<String>,
    pub(super) deprecated_attr: Option<String>,
    pub(super) allow_deprecated: bool,
    pub(super) allow_non_camel: bool,
    pub(super) rust_attrs: Vec<String>,
    pub(super) methods: Vec<MethodContext>,
    pub(super) unary_method_names: Vec<String>,
    pub(super) bidi_method_names: Vec<String>,
    pub(super) watch_methods: Vec<WatchMethodContext>,
    pub(super) enable_client: bool,
    pub(super) enable_server: bool,
}
