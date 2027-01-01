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
    pub(super) name: String,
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
}
