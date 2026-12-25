use crate::error::{IdlcError, IdlcResult};
use crate::generate::rust::util::{rust_ident, rust_passthrough_attrs_from_annotations};
use crate::generate::rust_axum::interface::{
    MethodContext, RaisesContext, RenderEnv, RepresentationContext,
    interface_http::{
        cors_layer, deprecated_context_from_http, http_method_code, http_method_fn,
        reqwest_method_code, security_context,
    },
    interface_method_flags::MethodFlags,
    interface_method_params::{MethodParamInput, MethodParams, collect_method_params},
    interface_method_support::{
        RequestPayloadKindInput, ReturnTransportContext, StreamingConstraintInput,
        ensure_streaming_constraints, method_struct_prefix, response_ty,
    },
};
use crate::generate::rust_axum::transport::TransportTracker;
use crate::generate::utils::stream::{RestStreamSupport, validate_rest_stream_target};
use xidl_parser::rest_hir::{
    HttpOperation, HttpRequestBodyShape, HttpResponseBodyShape, HttpStreamPayloadCodec,
    semantics::HttpStreamKind,
};

pub(crate) fn render_op_from_http(
    http_op: &HttpOperation,
    interface_name: &str,
    env: RenderEnv<'_>,
    transport: &mut TransportTracker,
) -> IdlcResult<MethodContext> {
    let op_name = &http_op.meta.name;
    validate_rest_stream_target(
        http_op,
        RestStreamSupport {
            target: "rust-axum",
            supports_bidi: true,
            requires_json_websocket: false,
            supports_raw_upgrade: true,
        },
    )?;
    let stream = http_op.meta.stream;
    let is_server_stream = matches!(stream.kind, Some(HttpStreamKind::Server));
    let is_client_stream = matches!(stream.kind, Some(HttpStreamKind::Client));
    let is_bidi_stream = matches!(stream.kind, Some(HttpStreamKind::Bidi));
    let upgrade_protocol = http_op.meta.upgrade_protocol.clone();
    let is_upgrade_websocket = matches!(
        http_op.meta.upgrade_mode,
        Some(xidl_parser::rest_hir::UpgradeMode::WebSocket)
    );
    // Raw upgrade keeps the Upgrade-handle API; WebSocket mode uses the bidi path.
    let is_upgrade = matches!(
        http_op.meta.upgrade_mode,
        Some(xidl_parser::rest_hir::UpgradeMode::Raw)
    );
    let websocket = http_op.meta.websocket.as_ref();
    let websocket_subprotocol = websocket.and_then(|cfg| cfg.subprotocol.clone());
    let websocket_heartbeat_ms = websocket.and_then(|cfg| cfg.heartbeat_ms);
    let websocket_max_message_bytes = websocket.and_then(|cfg| cfg.max_message_bytes);
    let allow_handshake_params = is_upgrade_websocket;
    let deprecated = deprecated_context_from_http(http_op);
    let security = security_context(&http_op.meta.security);
    if security.has_basic_auth && security.has_bearer_auth {
        return Err(IdlcError::rpc(format!(
            "operation '{op_name}' cannot combine @http_basic and @http_bearer"
        )));
    }

    let ret_ctx = ReturnTransportContext::for_operation(
        http_op.signature.return_type.as_ref(),
        env,
        transport,
    )?;

    let paths = http_op
        .meta
        .routes
        .iter()
        .map(|route| route.path.clone())
        .collect::<Vec<_>>();
    let path = paths
        .first()
        .cloned()
        .unwrap_or_else(|| format!("/{op_name}"));
    let struct_prefix = method_struct_prefix(interface_name, op_name);
    let mut params = MethodParams::default();
    collect_method_params(MethodParamInput {
        http_op,
        path: &path,
        transport,
        env,
        params: &mut params,
    })?;
    ensure_streaming_constraints(StreamingConstraintInput {
        op_name,
        is_client_stream,
        is_bidi_stream,
        allow_handshake_params,
        path_params: &params.path_params,
        query_params: &params.query_params,
        header_params: &params.header_params,
        cookie_params: &params.cookie_params,
    })?;

    let method = http_op.meta.method;
    let method_name = rust_ident(op_name);
    let has_auth = security.has_auth();
    let auth_in_request_struct = has_auth && !(is_client_stream || is_bidi_stream);
    let auth_wrapper_struct = (has_auth && (is_client_stream || is_bidi_stream))
        .then(|| format!("{struct_prefix}AuthRequest"));

    let has_inputs = !http_op.http.request.path.is_empty()
        || !http_op.http.request.query.is_empty()
        || !http_op.http.request.header.is_empty()
        || !http_op.http.request.cookie.is_empty()
        || !matches!(http_op.http.request.body.shape, HttpRequestBodyShape::Empty);

    let request_struct = if auth_in_request_struct || has_inputs {
        // Bidi stream item structs only carry body items.
        if is_bidi_stream && params.body_params.is_empty() && !auth_in_request_struct {
            None
        } else {
            Some(format!("{struct_prefix}Request"))
        }
    } else {
        None
    };

    // Bidi stream items are body-only so handshake params never leak into TIn.
    // Server/client streams keep the full request struct (path/query/body/auth).
    let request_ty = if is_bidi_stream && params.body_params.is_empty() {
        "()".to_string()
    } else {
        request_struct.clone().unwrap_or_else(|| "()".to_string())
    };

    // Handshake-scope params are passed separately on WebSocket/stream methods.
    let mut handshake_params = Vec::new();
    let mut handshake_param_names = Vec::new();
    if is_bidi_stream || is_client_stream {
        for ctx in params
            .path_params
            .iter()
            .chain(params.query_params.iter())
            .chain(params.header_params.iter())
            .chain(params.cookie_params.iter())
        {
            handshake_params.push(format!("{}: {}", ctx.name, ctx.ty));
            handshake_param_names.push(ctx.name.clone());
        }
    }

    let is_byte_stream = matches!(
        http_op.http.request.body.shape,
        HttpRequestBodyShape::Stream {
            codec: HttpStreamPayloadCodec::Bytes,
            ..
        }
    ) || matches!(
        http_op.http.response.body.shape,
        HttpResponseBodyShape::Stream {
            codec: HttpStreamPayloadCodec::Bytes,
            ..
        }
    );

    let request_payload_kind = RequestPayloadKindInput {
        has_auth_wrapper: auth_wrapper_struct.is_some(),
        is_client_stream,
        is_bidi_stream,
        is_byte_stream,
    }
    .kind();

    let params_list = if is_client_stream {
        handshake_params.clone()
    } else {
        params.params.clone()
    };
    let auth_param = (security.auth_source_method && has_auth).then(|| "xidl_auth".to_string());
    let mut server_param_names = params.server_param_names.clone();
    if !is_client_stream && !is_bidi_stream && has_auth {
        server_param_names.push("xidl_auth".to_string());
    }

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
    let total_outputs = out_params_count + usize::from(has_return);

    let is_text = matches!(
        http_op.http.request.body.codec,
        Some(xidl_parser::rest_hir::HttpBodyCodec::Text)
    );
    let request_body_flatten = matches!(
        http_op.http.request.body.shape,
        HttpRequestBodyShape::SingleValue { flatten, .. } if flatten || is_text
    );
    let response_body_is_value = matches!(
        http_op.http.response.body.shape,
        HttpResponseBodyShape::ReturnOnly { .. } | HttpResponseBodyShape::SingleValue { .. }
    );
    let response_include_return = has_return;
    let response_is_empty = matches!(
        http_op.http.response.body.shape,
        HttpResponseBodyShape::Empty
    );
    let response_struct = if total_outputs > 1 || (!has_return && out_params_count == 1) {
        Some(format!("{struct_prefix}Response"))
    } else {
        None
    };
    let response_ty_str = response_ty(http_op, &struct_prefix, &ret_ctx.ret);

    let raises = RaisesContext::for_operation(http_op, env, transport)?;
    let error_ty = (!http_op.meta.raises.is_empty()).then(|| format!("{struct_prefix}Error"));
    let representations = RepresentationContext::for_operation(http_op, env, transport)?;
    let union_accept = RepresentationContext::accept_header(&representations);
    let response_union = RepresentationContext::response_union(&representations, http_op, env);

    Ok(MethodContext {
        doc: MethodContext::documentation(http_op),
        flags: MethodFlags::default(),
        name: method_name.clone(),
        raw_name: op_name.clone(),
        rust_attrs: rust_passthrough_attrs_from_annotations(&http_op.meta.annotations),
        deprecated: deprecated.deprecated,
        deprecated_since: deprecated.since,
        deprecated_after: deprecated.after,
        deprecated_note: deprecated.note,
        deprecated_param_notes: params.deprecated_param_notes.clone(),
        raises_deprecated: raises.iter().any(|raise| raise.deprecated),
        params: params_list,
        param_names: params.param_names,
        server_params: params.server_params,
        server_param_names,
        ret: ret_ctx.ret,
        response_ty: response_ty_str,
        request_body_flatten,
        response_body_is_value,
        http_method: http_method_code(method),
        http_method_fn: http_method_fn(method),
        reqwest_method: reqwest_method_code(method),
        path,
        paths,
        cors_layer: cors_layer(http_op),
        struct_prefix,
        path_params: params.path_params,
        query_params: params.query_params,
        header_params: params.header_params,
        cookie_params: params.cookie_params,
        body_params: params.body_params,
        request_ty: request_ty.clone(),
        request_payload_kind,
        request_struct,
        auth_wrapper_struct,
        auth_in_request_struct,
        has_basic_auth: security.has_basic_auth,
        has_bearer_auth: security.has_bearer_auth,
        api_key_requirements: security.api_key_requirements,
        auth_source_interface: security.auth_source_interface,
        auth_source_method: security.auth_source_method,
        auth_param,
        auth_kind: security.auth_kind,
        basic_auth_realm: if security.has_basic_auth {
            http_op.meta.basic_auth_realm.clone().unwrap_or(method_name)
        } else {
            String::new()
        },
        request_params: params.request_params,
        response_struct,
        response_params: params.response_params,
        response_body_params: params.response_body_params,
        response_header_params: params.response_header_params,
        response_cookie_params: params.response_cookie_params,
        response_include_return,
        response_is_empty,
        return_is_unit: ret_ctx.return_is_unit,
        is_server_stream,
        is_client_stream,
        is_bidi_stream,
        is_byte_stream,
        is_upgrade,
        upgrade_protocol,
        is_upgrade_websocket,
        websocket_subprotocol,
        websocket_heartbeat_ms,
        websocket_max_message_bytes,
        handshake_params,
        handshake_param_names,
        request_item_ty: request_ty,
        ret_in_ty: ret_ctx.ret_in_ty,
        ret_out_ty: ret_ctx.ret_out_ty,
        ret_in_expr: ret_ctx.ret_in_expr,
        ret_out_expr: ret_ctx.ret_out_expr,
        ret_field_out_expr: ret_ctx.ret_field_out_expr,
        ret_value_in_expr: ret_ctx.ret_value_in_expr,
        ret_field_in_expr: ret_ctx.ret_field_in_expr,
        request_content_type: http_op
            .http
            .request
            .body
            .content_type
            .clone()
            .unwrap_or_default(),
        response_content_type: http_op
            .http
            .response
            .body
            .content_type
            .clone()
            .unwrap_or_default(),
        response_status: http_op.http.response.status.clone(),
        raises,
        error_ty,
        union_accept,
        representations,
        response_union,
    }
    .with_computed_flags())
}
