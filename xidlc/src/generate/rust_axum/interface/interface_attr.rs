use crate::error::IdlcResult;
use crate::generate::rust::util::{rust_ident, rust_passthrough_attrs_from_annotations};
use crate::generate::rust_axum::interface::interface_http::{
    cors_layer, deprecated_context_from_http, http_method_code, http_method_fn,
    reqwest_method_code, security_context,
};
use crate::generate::rust_axum::interface::interface_method_flags::MethodFlags;
use crate::generate::rust_axum::interface::interface_method_params::find_input_binding;
use crate::generate::rust_axum::interface::interface_method_support::{
    ReturnTransportContext, method_struct_prefix, param_source_code,
};
use crate::generate::rust_axum::interface::{MethodContext, ParamContext, ParamSource, RenderEnv};
use crate::generate::rust_axum::transport::{
    TransportDirection, TransportTracker, decode_expr, encode_expr,
};
use xidl_parser::hir;
use xidl_parser::rest_hir::{HttpOperation, semantics::HttpStreamKind};

pub(crate) fn render_attr_operation_from_http(
    http_op: &HttpOperation,
    interface_name: &str,
    env: RenderEnv<'_>,
    transport: &mut TransportTracker,
) -> IdlcResult<MethodContext> {
    let rust_attrs = rust_passthrough_attrs_from_annotations(&http_op.meta.annotations);
    let deprecated = deprecated_context_from_http(http_op);
    let security = security_context(&http_op.meta.security);
    let has_auth = security.has_auth();

    let has_inputs = !http_op.signature.params.is_empty()
        || matches!(
            http_op.meta.stream.kind,
            Some(HttpStreamKind::Client | HttpStreamKind::Bidi)
        );

    let request_struct = if has_auth || has_inputs {
        Some(format!(
            "{}Request",
            method_struct_prefix(interface_name, &http_op.meta.name)
        ))
    } else {
        None
    };
    let request_ty = request_struct.clone().unwrap_or_else(|| "()".to_string());
    let mut params = Vec::new();
    let mut param_names = Vec::new();
    let mut server_params = Vec::new();
    let mut server_param_names = Vec::new();
    let mut request_params = Vec::new();
    let mut body_params = Vec::new();

    for p in &http_op.signature.params {
        if matches!(
            p.direction,
            xidl_parser::rest_hir::HttpSignatureParamDirection::In
                | xidl_parser::rest_hir::HttpSignatureParamDirection::InOut
        ) {
            let param_name = rust_ident(&p.name);
            let ty = env.axum_type(&p.ty)?;
            params.push(format!("{param_name}: {ty}"));
            param_names.push(param_name.clone());
            server_params.push(format!("{param_name}: {ty}"));
            server_param_names.push(param_name.clone());

            let (_, wire_name) = find_input_binding(http_op, &p.name, false);

            let in_ty = transport.map_type(&p.ty, TransportDirection::In, env.scope())?;
            let request_param = ParamContext {
                name: param_name.clone(),
                raw_name: p.name.clone(),
                wire_name,
                path_template_name: String::new(),
                ty: ty.clone(),
                in_ty: in_ty.clone(),
                in_base_ty: in_ty,
                out_ty: transport.map_type(&p.ty, TransportDirection::Out, env.scope())?,
                source: param_source_code(ParamSource::Body),
                multipart_kind: None,
                serde_rename: None,
                is_sequence: matches!(&p.ty, xidl_parser::hir::TypeSpec::SequenceType(_)),
                is_bounded_sequence: matches!(&p.ty, hir::TypeSpec::SequenceType(sequence) if sequence.len.is_some()),

                is_floating: match &p.ty {
                    xidl_parser::hir::TypeSpec::FloatingPtType => true,
                    xidl_parser::hir::TypeSpec::SequenceType(sequence) => {
                        matches!(*sequence.ty, xidl_parser::hir::TypeSpec::FloatingPtType)
                    }
                    _ => false,
                },
                in_item_ty: transport.map_type(&p.ty, TransportDirection::In, env.scope())?,
                out_item_ty: transport.map_type(&p.ty, TransportDirection::Out, env.scope())?,
                header_item_ty: ty.clone(),
                header_item_is_string: false,
                header_item_is_primitive: false,
                cookie_item_ty: ty.clone(),
                cookie_item_is_string: false,
                cookie_item_is_primitive: false,
                optional: false,
                inner_ty: ty.clone(),
                flatten: false,
                in_expr: decode_expr(&param_name, &p.ty, env.scope(), env.renderer)?,
                out_expr: encode_expr(&param_name, &p.ty, env.scope(), env.renderer)?,
                field_in_expr: decode_expr(
                    &format!("value.{param_name}"),
                    &p.ty,
                    env.scope(),
                    env.renderer,
                )?,
                field_out_expr: encode_expr(
                    &format!("value.{param_name}"),
                    &p.ty,
                    env.scope(),
                    env.renderer,
                )?,
                value_in_expr: decode_expr("value", &p.ty, env.scope(), env.renderer)?,
                body_in_expr: decode_expr("body", &p.ty, env.scope(), env.renderer)?,
                resp_out_expr: encode_expr("resp_value", &p.ty, env.scope(), env.renderer)?,
            };
            request_params.push(request_param.clone());
            body_params.push(request_param);
        }
    }

    let ret_ctx = ReturnTransportContext::for_operation(
        http_op.signature.return_type.as_ref(),
        env,
        transport,
    )?;
    if has_auth {
        server_param_names.push("xidl_auth".to_string());
    }

    Ok(MethodContext {
        doc: MethodContext::documentation(http_op),
        flags: MethodFlags::default(),
        name: rust_ident(&http_op.meta.name),
        raw_name: http_op.meta.name.clone(),
        rust_attrs,
        deprecated_param_notes: Vec::new(),
        raises_deprecated: false,
        deprecated: deprecated.deprecated,
        deprecated_since: deprecated.since,
        deprecated_after: deprecated.after,
        deprecated_note: deprecated.note,
        params,
        param_names,
        server_params,
        server_param_names,
        ret: ret_ctx.ret.clone(),
        response_ty: ret_ctx.ret,
        request_body_flatten: matches!(
            http_op.http.request.body.shape,
            xidl_parser::rest_hir::HttpRequestBodyShape::SingleValue { flatten, .. }
                if flatten
                    || matches!(
                        http_op.http.request.body.codec,
                        Some(xidl_parser::rest_hir::HttpBodyCodec::Text)
                    )
        ),
        response_body_is_value: matches!(
            http_op.http.response.body.shape,
            xidl_parser::rest_hir::HttpResponseBodyShape::ReturnOnly { .. }
                | xidl_parser::rest_hir::HttpResponseBodyShape::SingleValue { .. }
        ),
        http_method: http_method_code(http_op.meta.method),
        http_method_fn: http_method_fn(http_op.meta.method),
        reqwest_method: reqwest_method_code(http_op.meta.method),
        paths: http_op
            .meta
            .routes
            .iter()
            .map(|route| route.path.clone())
            .collect(),
        path: http_op
            .meta
            .routes
            .first()
            .map(|route| route.path.clone())
            .unwrap_or_default(),
        cors_layer: cors_layer(http_op),
        struct_prefix: method_struct_prefix(interface_name, &http_op.meta.name),
        path_params: Vec::new(),
        query_params: Vec::new(),
        header_params: Vec::new(),
        cookie_params: Vec::new(),
        body_params,
        request_ty,
        request_payload_kind: "direct",
        request_struct,
        auth_wrapper_struct: None,
        auth_in_request_struct: has_auth,
        has_basic_auth: security.has_basic_auth,
        has_bearer_auth: security.has_bearer_auth,
        api_key_requirements: security.api_key_requirements,
        auth_source_interface: security.auth_source_interface,
        auth_source_method: security.auth_source_method,
        auth_param: None,
        auth_kind: security.auth_kind,
        basic_auth_realm: http_op.meta.basic_auth_realm.clone().unwrap_or_default(),
        request_params,
        response_struct: None,
        response_params: Vec::new(),
        response_body_params: Vec::new(),
        response_header_params: Vec::new(),
        response_cookie_params: Vec::new(),
        response_include_return: !ret_ctx.return_is_unit,
        response_is_empty: ret_ctx.return_is_unit,
        return_is_unit: ret_ctx.return_is_unit,
        is_server_stream: matches!(http_op.meta.stream.kind, Some(HttpStreamKind::Server)),
        is_client_stream: matches!(http_op.meta.stream.kind, Some(HttpStreamKind::Client)),
        is_bidi_stream: matches!(http_op.meta.stream.kind, Some(HttpStreamKind::Bidi)),
        is_byte_stream: false,
        is_upgrade: false,
        upgrade_protocol: None,
        is_upgrade_websocket: false,
        websocket_subprotocol: None,
        websocket_heartbeat_ms: None,
        websocket_max_message_bytes: None,
        handshake_params: Vec::new(),
        handshake_param_names: Vec::new(),
        request_item_ty: "()".to_string(),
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
            .unwrap_or_else(|| "application/json".to_string()),
        response_content_type: http_op
            .http
            .response
            .body
            .content_type
            .clone()
            .unwrap_or_else(|| "application/json".to_string()),
        response_status: http_op.http.response.status.clone(),
        // Attribute-generated operations carry no raises channel.
        raises: Vec::new(),
        error_ty: None,
        representations: Vec::new(),
        union_accept: None,
        response_union: String::new(),
    }
    .with_computed_flags())
}
