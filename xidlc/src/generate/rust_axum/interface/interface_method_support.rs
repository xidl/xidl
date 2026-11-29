use crate::error::{IdlcError, IdlcResult};
use crate::generate::rust_axum::interface::{ParamContext, ParamSource, RenderEnv};
use crate::generate::rust_axum::transport::{
    TransportDirection, TransportTracker, decode_expr, encode_expr,
};
use convert_case::{Case, Casing};
use xidl_parser::hir;
use xidl_parser::rest_hir::HttpOperation;

/// One parameter whose transport type is being rendered.
pub(crate) struct TransportParamTypeInput<'a> {
    /// Declared parameter type.
    pub(crate) ty: &'a hir::TypeSpec,
    /// Whether the parameter is optional.
    pub(crate) optional: bool,
    /// Direction of the transport conversion.
    pub(crate) direction: TransportDirection,
}

pub(crate) fn transport_param_type(
    input: TransportParamTypeInput<'_>,
    transport: &mut TransportTracker,
    env: RenderEnv<'_>,
) -> IdlcResult<String> {
    let inner = transport.map_type(input.ty, input.direction, env.scope())?;
    Ok(if input.optional {
        format!("Option<{inner}>")
    } else {
        inner
    })
}

pub(crate) fn method_struct_prefix(interface_name: &str, method_name: &str) -> String {
    let interface = interface_name.strip_prefix("r#").unwrap_or(interface_name);
    let method = method_name.strip_prefix("r#").unwrap_or(method_name);
    format!(
        "{}{}",
        interface.to_case(Case::Pascal),
        method.to_case(Case::Pascal)
    )
}

pub(crate) fn op_return_ty(op_ty: &hir::OpTypeSpec, env: RenderEnv<'_>) -> IdlcResult<String> {
    match op_ty {
        hir::OpTypeSpec::Void => Ok("()".to_string()),
        hir::OpTypeSpec::TypeSpec(ty) => env.axum_type(ty),
    }
}

pub(crate) fn op_decode_expr(op_ty: &hir::OpTypeSpec, env: RenderEnv<'_>) -> IdlcResult<String> {
    match op_ty {
        hir::OpTypeSpec::Void => Ok("()".to_string()),
        hir::OpTypeSpec::TypeSpec(ty) => decode_expr("body", ty, env.scope()),
    }
}

pub(crate) fn op_encode_expr(op_ty: &hir::OpTypeSpec, env: RenderEnv<'_>) -> IdlcResult<String> {
    match op_ty {
        hir::OpTypeSpec::Void => Ok("()".to_string()),
        hir::OpTypeSpec::TypeSpec(ty) => encode_expr("resp_value", ty, env.scope()),
    }
}

/// Inputs that determine the HTTP request payload type.
pub(crate) struct RequestPayloadTypeInput<'a> {
    /// Request struct name.
    pub(crate) request_ty: &'a str,
    /// Auth wrapper struct, when the payload is auth-scoped.
    pub(crate) auth_wrapper_struct: &'a Option<String>,
    /// Whether the operation accepts a client stream.
    pub(crate) is_client_stream: bool,
    /// Whether the operation uses a bidirectional stream.
    pub(crate) is_bidi_stream: bool,
    /// Whether the stream payload is raw bytes.
    pub(crate) is_byte_stream: bool,
    /// Response type paired with a bidirectional stream.
    pub(crate) response_ty: &'a str,
}

pub(crate) fn request_payload_ty(input: RequestPayloadTypeInput<'_>) -> String {
    if let Some(wrapper) = input.auth_wrapper_struct {
        return wrapper.clone();
    }
    if input.is_client_stream {
        if input.is_byte_stream {
            "xidl_rust_axum::stream::ByteStream".to_string()
        } else {
            format!("xidl_rust_axum::stream::NdjsonStream<{}>", input.request_ty)
        }
    } else if input.is_bidi_stream {
        format!(
            "xidl_rust_axum::stream::BidiServerStream<{}, {}>",
            input.request_ty, input.response_ty
        )
    } else {
        input.request_ty.to_string()
    }
}

pub(crate) fn response_ty(http_op: &HttpOperation, struct_prefix: &str, ret_ty: &str) -> String {
    let out_params_count = http_op
        .signature
        .params
        .iter()
        .filter(|p| {
            matches!(
                p.direction,
                xidl_parser::rest_hir::HttpSignatureParamDirection::Out
                    | xidl_parser::rest_hir::HttpSignatureParamDirection::InOut
            )
        })
        .count();
    let has_return = http_op.signature.return_type.is_some();

    if (has_return && out_params_count > 0)
        || out_params_count > 1
        || (!has_return && out_params_count == 1)
    {
        format!("{struct_prefix}Response")
    } else if has_return {
        ret_ty.to_string()
    } else {
        "()".to_string()
    }
}

/// Inputs for validating stream method parameter placement.
pub(crate) struct StreamingConstraintInput<'a> {
    /// Source operation being validated.
    pub(crate) op: &'a hir::OpDcl,
    /// Whether the operation accepts a client stream.
    pub(crate) is_client_stream: bool,
    /// Whether the operation uses a bidirectional stream.
    pub(crate) is_bidi_stream: bool,
    /// Whether WebSocket handshake parameters are allowed.
    pub(crate) allow_handshake_params: bool,
    /// Path parameters of the operation.
    pub(crate) path_params: &'a [ParamContext],
    /// Query parameters of the operation.
    pub(crate) query_params: &'a [ParamContext],
    /// Header parameters of the operation.
    pub(crate) header_params: &'a [ParamContext],
    /// Cookie parameters of the operation.
    pub(crate) cookie_params: &'a [ParamContext],
}

pub(crate) fn ensure_streaming_constraints(input: StreamingConstraintInput<'_>) -> IdlcResult<()> {
    let has_non_body = !input.path_params.is_empty()
        || !input.query_params.is_empty()
        || !input.header_params.is_empty()
        || !input.cookie_params.is_empty();
    if input.is_client_stream && has_non_body {
        return Err(IdlcError::rpc(format!(
            "@client_stream method '{}' currently supports body parameters only",
            input.op.ident
        )));
    }
    if input.is_bidi_stream && has_non_body && !input.allow_handshake_params {
        return Err(IdlcError::rpc(format!(
            "@bidi_stream method '{}' currently supports body parameters only",
            input.op.ident
        )));
    }
    Ok(())
}

pub(crate) fn path_param_template_name(path: &str, source: ParamSource, wire_name: &str) -> String {
    if matches!(source, ParamSource::Path) && path.contains(&format!("{{*{wire_name}}}")) {
        format!("*{wire_name}")
    } else {
        wire_name.to_string()
    }
}

pub(crate) fn param_source_code(source: ParamSource) -> String {
    match source {
        ParamSource::Query => "ParamSource::Query".to_string(),
        ParamSource::Body => "ParamSource::Body".to_string(),
        ParamSource::Path => "ParamSource::Path".to_string(),
        ParamSource::Header => "ParamSource::Header".to_string(),
        ParamSource::Cookie => "ParamSource::Cookie".to_string(),
    }
}
