use crate::error::{IdlcError, IdlcResult};
use crate::generate::rust_axum::interface::{
    ParamContext, ParamSource, RenderEnv, RepresentationContext,
};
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

pub(crate) fn op_return_ty(
    return_type: Option<&hir::TypeSpec>,
    env: RenderEnv<'_>,
) -> IdlcResult<String> {
    match return_type {
        None => Ok("()".to_string()),
        Some(ty) => env.axum_type(ty),
    }
}

pub(crate) fn op_decode_expr(
    source: &str,
    return_type: Option<&hir::TypeSpec>,
    env: RenderEnv<'_>,
) -> IdlcResult<String> {
    match return_type {
        None => Ok("()".to_string()),
        Some(ty) => decode_expr(source, ty, env.scope(), env.renderer),
    }
}

pub(crate) fn op_encode_expr(
    source: &str,
    return_type: Option<&hir::TypeSpec>,
    env: RenderEnv<'_>,
) -> IdlcResult<String> {
    match return_type {
        None => Ok("()".to_string()),
        Some(ty) => encode_expr(source, ty, env.scope(), env.renderer),
    }
}

impl TransportParamTypeInput<'_> {
    /// Returns the multipart wire part kind for a body parameter when applicable.
    pub(crate) fn multipart_part_kind(
        op: &HttpOperation,
        source: ParamSource,
        name: &str,
    ) -> Option<&'static str> {
        if !matches!(source, ParamSource::Body) || !op.http.request.body.is_multipart() {
            return None;
        }
        match &op.http.request.body.shape {
            xidl_parser::rest_hir::HttpRequestBodyShape::Object { fields } => fields
                .iter()
                .find(|field| field.source_param == name)
                .map(|field| field.resolved_multipart_kind().as_str()),
            _ => None,
        }
    }

    /// Returns whether the wire type resolves to a floating-point scalar or sequence.
    pub(crate) fn wire_is_floating(
        wire_ty: &hir::TypeSpec,
        is_multipart: bool,
        env: RenderEnv<'_>,
    ) -> bool {
        match wire_ty {
            hir::TypeSpec::FloatingPtType => true,
            hir::TypeSpec::SequenceType(sequence) => {
                if is_multipart {
                    matches!(
                        env.scope().resolve_alias(&sequence.ty),
                        hir::TypeSpec::FloatingPtType
                    )
                } else {
                    matches!(*sequence.ty, hir::TypeSpec::FloatingPtType)
                }
            }
            _ => false,
        }
    }
}

/// Precomputed return-value types and transport expressions for one operation.
pub(crate) struct ReturnTransportContext {
    pub(crate) ret: String,
    pub(crate) ret_in_ty: String,
    pub(crate) ret_out_ty: String,
    pub(crate) ret_in_expr: String,
    pub(crate) ret_out_expr: String,
    pub(crate) ret_field_out_expr: String,
    pub(crate) ret_value_in_expr: String,
    pub(crate) ret_field_in_expr: String,
    pub(crate) return_is_unit: bool,
}

impl ReturnTransportContext {
    pub(crate) fn for_operation(
        return_type: Option<&hir::TypeSpec>,
        env: RenderEnv<'_>,
        transport: &mut TransportTracker,
    ) -> IdlcResult<Self> {
        let ret = op_return_ty(return_type, env)?;
        let ret_in_ty = match return_type {
            None => "()".to_string(),
            Some(ty) => transport.map_type(ty, TransportDirection::In, env.scope())?,
        };
        let ret_out_ty = match return_type {
            None => "()".to_string(),
            Some(ty) => transport.map_type(ty, TransportDirection::Out, env.scope())?,
        };
        Ok(Self {
            ret,
            ret_in_ty,
            ret_out_ty,
            ret_in_expr: op_decode_expr("body", return_type, env)?,
            ret_out_expr: op_encode_expr("resp_value", return_type, env)?,
            ret_field_out_expr: op_encode_expr("value.r#return", return_type, env)?,
            ret_value_in_expr: op_decode_expr("value", return_type, env)?,
            ret_field_in_expr: op_decode_expr("value.r#return", return_type, env)?,
            return_is_unit: return_type.is_none(),
        })
    }
}

impl RepresentationContext {
    pub(crate) fn for_operation(
        http_op: &HttpOperation,
        env: RenderEnv<'_>,
        transport: &mut TransportTracker,
    ) -> IdlcResult<Vec<Self>> {
        http_op
            .http
            .response
            .representations
            .iter()
            .map(|repr| {
                Ok(Self {
                    variant: repr.content_type.idl_name().to_string(),
                    content_type: repr.content_type.as_str().to_string(),
                    ty: env.axum_type(&repr.ty)?,
                    wire_ty: transport.map_type(&repr.ty, TransportDirection::Out, env.scope())?,
                    encode_expr: encode_expr("payload", &repr.ty, env.scope(), env.renderer)?,
                    decode_expr: decode_expr("payload", &repr.ty, env.scope(), env.renderer)?,
                    is_byte: repr.is_byte,
                    is_bounded_sequence: matches!(
                        &repr.ty,
                        hir::TypeSpec::SequenceType(sequence) if sequence.len.is_some()
                    ),
                })
            })
            .collect()
    }

    pub(crate) fn accept_header(representations: &[Self]) -> Option<String> {
        (!representations.is_empty()).then(|| {
            representations
                .iter()
                .map(|repr| repr.content_type.clone())
                .collect::<Vec<_>>()
                .join(", ")
        })
    }

    pub(crate) fn response_union(
        representations: &[Self],
        http_op: &HttpOperation,
        env: RenderEnv<'_>,
    ) -> String {
        if representations.is_empty() {
            return String::new();
        }
        match http_op.signature.return_type.as_ref() {
            Some(hir::TypeSpec::ScopedName(scoped)) => env.render_scoped_name(scoped),
            _ => String::new(),
        }
    }
}

/// Inputs that determine the HTTP request payload category.
pub(crate) struct RequestPayloadKindInput {
    /// Whether the payload is wrapped in an auth struct.
    pub(crate) has_auth_wrapper: bool,
    /// Whether the operation accepts a client stream.
    pub(crate) is_client_stream: bool,
    /// Whether the operation uses a bidirectional stream.
    pub(crate) is_bidi_stream: bool,
    /// Whether the stream payload is raw bytes.
    pub(crate) is_byte_stream: bool,
}

impl RequestPayloadKindInput {
    pub(crate) fn kind(self) -> &'static str {
        if self.has_auth_wrapper {
            "auth_wrapper"
        } else if self.is_client_stream {
            if self.is_byte_stream {
                "byte_stream"
            } else {
                "ndjson_stream"
            }
        } else if self.is_bidi_stream {
            "bidi_stream"
        } else {
            "direct"
        }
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
    /// Source operation name being validated.
    pub(crate) op_name: &'a str,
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
            input.op_name
        )));
    }
    if input.is_bidi_stream && has_non_body && !input.allow_handshake_params {
        return Err(IdlcError::rpc(format!(
            "@bidi_stream method '{}' currently supports body parameters only",
            input.op_name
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
