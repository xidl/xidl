//! Serializable template view structs for Go JSON-RPC rendering.

use crate::generate::go::GoImport;
use serde::Serialize;
use xidl_parser::hir::ParserProperties;

/// Top-level template payload passed to `spec.go.j2`.
#[derive(Serialize)]
pub struct GoJsonRpcSpecView {
    pub(crate) package_name: String,
    pub(crate) opt: ParserProperties,
    pub(crate) imports: Vec<GoImport>,
    pub(crate) interfaces: Vec<InterfaceView>,
}

/// Template view for one IDL interface.
#[derive(Serialize)]
pub struct InterfaceView {
    /// Exported Go identifier prefix for this interface (e.g. `MathCalc`).
    pub go_name: String,
    /// Doc comment lines extracted from interface annotations.
    pub doc_lines: Vec<String>,
    /// Projected methods in declaration order.
    pub methods: Vec<MethodView>,
    /// Any additional watch helpers not already covered by `methods`.
    pub extra_watches: Vec<WatchView>,
    /// Wire method names routed through `HandleCall`.
    pub unary_rpc_names: Vec<String>,
    /// Wire method names routed through `HandleStream`.
    pub stream_rpc_names: Vec<String>,
    /// Whether an IDL operation already claims the Go method name `RPC`.
    pub has_rpc_method: bool,
    /// Whether an IDL operation already claims the Go method name `Close`.
    pub has_close_method: bool,
}

/// Template view for one projected JSON-RPC operation or attribute accessor.
#[derive(Serialize)]
pub struct MethodView {
    /// Doc comment lines extracted from operation annotations.
    pub doc_lines: Vec<String>,
    /// Exported Go method identifier.
    pub go_name: String,
    /// Wire JSON-RPC method string (`module.Interface.op`).
    pub rpc_name: String,
    /// PascalCase prefix for per-method Params, Result, and error helpers.
    pub struct_prefix: String,
    /// Invocation kind (`"unary"`, `"oneway"`, `"server_stream"`, `"client_stream"`, `"bidi_stream"`, `"stream_source"`).
    pub kind: &'static str,
    /// Name of the request/stream input struct (`<Interface><Method>Params`).
    pub params_struct: String,
    /// Whether `params_struct` must be emitted in Go source.
    pub emit_params_struct: bool,
    /// Input fields carried by `params_struct` and method arguments.
    pub params_fields: Vec<FieldView>,
    /// Required wire parameter keys that must be present and non-null.
    pub required_non_null_params: Vec<String>,
    /// Required `any` wire parameter keys that must be present (null allowed).
    pub required_present_params: Vec<String>,
    /// Name of the response/stream output struct (`<Interface><Method>Result`).
    pub result_struct: String,
    /// Whether `result_struct` must be emitted in Go source.
    pub emit_result_struct: bool,
    /// Output fields carried by `result_struct`.
    pub result_fields: Vec<FieldView>,
    /// Result shape (`"empty"`, `"single_return"`, `"single_output"`, `"multi"`).
    pub response_kind: &'static str,
    /// Go struct field name when `response_kind` has a single value.
    pub single_result_field: String,
    /// Wire JSON key name when `response_kind` has a single value.
    pub single_result_wire_name: String,
    /// Go return type for unary/client-stream signatures (empty when void).
    pub return_ty: String,
    /// Go `Out` type parameter for `ClientStreamWriter[In, Out]`.
    pub client_stream_ret_ty: String,
    /// Go inbound stream item type for `@client_stream` and `@bidi_stream`.
    pub stream_in_ty: String,
    /// Go outbound stream item type for `@server_stream`, `StreamSource`, and `@bidi_stream`.
    pub stream_out_ty: String,
    /// Declared `raises(...)` exceptions resolved for this operation.
    pub exceptions: Vec<ExceptionView>,
}

/// Template view for an extra `@server_stream` attribute watch helper.
#[derive(Serialize)]
pub struct WatchView {
    /// Exported Go watch method identifier.
    pub go_name: String,
    /// Go item type yielded by the watch stream.
    pub item_ty: String,
    /// Wire JSON-RPC method string.
    pub stream_rpc_name: String,
}

/// Template view for one struct field / method parameter.
#[derive(Serialize)]
pub struct FieldView {
    /// Doc comment lines extracted from parameter annotations.
    pub doc_lines: Vec<String>,
    /// Exported Go struct field identifier.
    pub field_name: String,
    /// Sanitized Go parameter identifier for method signatures.
    pub arg_name: String,
    /// Rendered Go type (pointer-wrapped when `@optional`).
    pub go_type: String,
    /// Standard `encoding/json` struct tag value.
    pub json_tag: String,
    /// `xidl-go-codec` `xjson` struct tag value.
    pub xjson_tag: String,
}

/// Template view for one `raises(...)` IDL exception on an operation.
#[derive(Serialize)]
pub struct ExceptionView {
    /// Qualified or local Go struct name (without leading `*`).
    pub go_type: String,
    /// Canonical dotted wire identifier (`module.Failure` or `Failure`).
    pub wire_name: String,
    /// Unqualified IDL exception identifier (`Failure`).
    pub short_name: String,
    /// Required wire field names for structural rehydration fallback.
    pub required_fields: Vec<String>,
    /// All declared wire field names on this exception.
    pub all_fields: Vec<String>,
}
