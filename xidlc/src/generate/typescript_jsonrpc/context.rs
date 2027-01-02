use crate::generate::typescript::definition::contexts::{FieldTypeContext, TsType};
use serde::Serialize;

/// TypeScript type representation extended with JSON-RPC streaming and `unknown` wrappers.
#[derive(Serialize, Clone)]
#[serde(untagged)]
pub(super) enum RpcTsType {
    Base(TsType),
    Ext(RpcTsTypeExt),
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", content = "data")]
pub(super) enum RpcTsTypeExt {
    Optional(Box<RpcTsType>),
    Unknown,
}

impl RpcTsType {
    pub(super) fn base(ty: TsType) -> Self {
        Self::Base(ty)
    }

    pub(super) fn void_ty() -> Self {
        Self::Base(TsType::Void)
    }

    pub(super) fn unknown() -> Self {
        Self::Ext(RpcTsTypeExt::Unknown)
    }

    pub(super) fn named(name: String) -> Self {
        Self::Base(TsType::ScopedName(name))
    }
}

#[derive(Clone, Copy)]
pub(super) struct RenderFlags {
    pub(super) enable_client: bool,
    pub(super) enable_server: bool,
}

#[derive(Serialize)]
pub(super) struct SpecFileContext {
    pub(super) file_stem: String,
    pub(super) imports: Vec<String>,
    pub(super) root_import: bool,
    pub(super) root_value_import: bool,
    pub(super) has_interfaces: bool,
    pub(super) enable_client: bool,
    pub(super) enable_server: bool,
    pub(super) blocks: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct ModuleBlockContext {
    pub(super) ident: String,
    pub(super) doc: Vec<String>,
    pub(super) blocks: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct StructBlockContext {
    pub(super) ident: String,
    pub(super) extends: Option<Vec<TsType>>,
    pub(super) fields: Vec<FieldTypeContext>,
    pub(super) doc: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct EnumBlockContext {
    pub(super) ident: String,
    pub(super) members: Vec<String>,
    pub(super) doc: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct UnionBlockContext {
    pub(super) ident: String,
    pub(super) variants: Vec<TsType>,
    pub(super) doc: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct TypedefBlockContext {
    pub(super) name: String,
    pub(super) type_expr: TsType,
    pub(super) doc: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct ExceptionFieldContext {
    pub(super) ident: String,
    pub(super) prop: String,
    pub(super) wire_name: String,
    pub(super) ty: TsType,
    pub(super) optional: bool,
    pub(super) conflicts_with_error: bool,
}

#[derive(Serialize)]
pub(super) struct ExceptionContext {
    pub(super) ident: String,
    pub(super) raw_name: String,
    pub(super) doc: Vec<String>,
    pub(super) fields: Vec<ExceptionFieldContext>,
    pub(super) all_optional: bool,
}

#[derive(Serialize, Clone)]
pub(super) struct MethodParamContext {
    pub(super) ident: String,
    pub(super) prop: String,
    pub(super) wire_name: String,
    pub(super) ty: TsType,
    pub(super) optional: bool,
    pub(super) trailing_optional: bool,
}

#[derive(Serialize, Clone)]
pub(super) struct MethodOutputContext {
    pub(super) prop: String,
    pub(super) wire_name: String,
    pub(super) ty: TsType,
    pub(super) optional: bool,
}

#[derive(Serialize)]
pub(super) struct MethodContext {
    pub(super) kind: String,
    pub(super) is_oneway: bool,
    pub(super) name: String,
    pub(super) rpc_name: String,
    pub(super) doc: Vec<String>,
    pub(super) params_struct: String,
    pub(super) emit_params_struct: bool,
    pub(super) params_fields: Vec<MethodParamContext>,
    pub(super) required_wire_names: Vec<String>,
    pub(super) nullable_wire_names: Vec<String>,
    pub(super) response_kind: String,
    pub(super) response_struct: String,
    pub(super) emit_response_struct: bool,
    pub(super) response_fields: Vec<MethodOutputContext>,
    pub(super) response_single_wire_name: String,
    pub(super) response_single_optional: bool,
    pub(super) ret_ty: RpcTsType,
    pub(super) stream_in_ty: RpcTsType,
    pub(super) stream_out_ty: RpcTsType,
    pub(super) raises_decoders: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct InterfaceContext {
    pub(super) ident: String,
    pub(super) doc: Vec<String>,
    pub(super) nested_blocks: Vec<String>,
    pub(super) methods: Vec<MethodContext>,
    pub(super) unary_method_names: Vec<String>,
    pub(super) stream_method_names: Vec<String>,
    pub(super) enable_client: bool,
    pub(super) enable_server: bool,
}
