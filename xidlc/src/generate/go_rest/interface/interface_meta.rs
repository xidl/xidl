use crate::error::IdlcResult;
use crate::generate::go::GoScope;
use crate::generate::go_rest::{GoRestRenderContext, MethodMeta, ParamMeta, ParamSource};
use convert_case::{Case, Casing};
use xidl_parser::rest_hir::{
    HttpInterface, HttpOperation, HttpOutputSource, HttpRequestBodyShape, HttpResponseBodyShape,
    HttpSignatureParam,
};

use super::interface_meta_support::{deprecated_context, validate_stream_support};

pub(crate) fn build_method_meta(
    interface_name: &str,
    op: &HttpOperation,
    interface: &HttpInterface,
    context: &GoRestRenderContext<'_>,
) -> IdlcResult<MethodMeta> {
    validate_stream_support(op)?;
    let versioned_modules = context.versioned_modules;
    let version_parameter = context.version_parameter(&interface.module_path);
    let mut path = interface.module_path.clone();
    path.push(interface.name.clone());
    let scope = context.scope(&path);
    let http_method = op.meta.method;
    let deprecated = deprecated_context(op);
    let (security, basic_realm) = match &op.meta.security {
        None => (Vec::new(), None),
        Some(profile) => (
            profile.requirements.clone(),
            op.meta.basic_auth_realm.clone(),
        ),
    };

    let mut request_params = Vec::new();
    let mut path_params = Vec::new();
    let mut query_params = Vec::new();
    let mut header_params = Vec::new();
    let mut cookie_params = Vec::new();
    let mut body_params = Vec::new();

    for p in &op.signature.params {
        if matches!(
            p.direction,
            xidl_parser::rest_hir::HttpSignatureParamDirection::In
                | xidl_parser::rest_hir::HttpSignatureParamDirection::InOut
        ) {
            let meta = build_param_meta(op, p, scope);
            request_params.push(meta.clone());
            match meta.source {
                ParamSource::Path => path_params.push(meta),
                ParamSource::Query => query_params.push(meta),
                ParamSource::Header => header_params.push(meta),
                ParamSource::Cookie => cookie_params.push(meta),
                ParamSource::Body => body_params.push(meta),
            }
        }
    }

    let mut response_body_params = Vec::new();
    let mut response_header_params = Vec::new();
    let mut response_cookie_params = Vec::new();

    for p in &op.signature.params {
        if matches!(
            p.direction,
            xidl_parser::rest_hir::HttpSignatureParamDirection::Out
                | xidl_parser::rest_hir::HttpSignatureParamDirection::InOut
        ) {
            let meta = build_response_param_meta(op, p, scope);
            match meta.source {
                ParamSource::Header => response_header_params.push(meta),
                ParamSource::Cookie => response_cookie_params.push(meta),
                _ => response_body_params.push(meta),
            }
        }
    }

    let struct_prefix = format!("{}{}", interface_name, op.meta.name.to_case(Case::Pascal));
    let request_struct = format!("{struct_prefix}Request");
    let response_struct = format!("{struct_prefix}Response");

    let is_multipart_body = op.http.request.body.is_multipart();
    let (request_body_struct, request_body_direct_field, request_body_direct_ty) =
        if is_multipart_body {
            (None, None, None)
        } else {
            match &op.http.request.body.shape {
                HttpRequestBodyShape::Object { .. } => {
                    (Some(format!("{struct_prefix}RequestBody")), None, None)
                }
                // One body parameter is the request body as-is, flatten or not.
                HttpRequestBodyShape::SingleValue {
                    source_param, ty, ..
                } => (
                    None,
                    Some(source_param.to_case(Case::Pascal)),
                    Some(scope.type_ref(ty)),
                ),
                _ => (None, None, None),
            }
        };

    let return_ty = op
        .signature
        .return_type
        .as_ref()
        .map(|ty| scope.type_ref(ty));

    let (response_body_struct, response_body_direct_field, response_body_direct_ty) =
        match &op.http.response.body.shape {
            HttpResponseBodyShape::Object { .. } => {
                (Some(format!("{struct_prefix}ResponseBody")), None, None)
            }
            HttpResponseBodyShape::ReturnOnly { ty } => {
                (None, Some("Return".to_string()), Some(scope.type_ref(ty)))
            }
            HttpResponseBodyShape::SingleValue { source, ty } => {
                let name = match source {
                    HttpOutputSource::ReturnValue => "Return".to_string(),
                    HttpOutputSource::Param { name } => name.to_case(Case::Pascal),
                };
                let optional = match source {
                    HttpOutputSource::Param { name } => response_body_params
                        .iter()
                        .any(|param| param.raw_name == *name && param.optional),
                    HttpOutputSource::ReturnValue => false,
                };
                let direct_ty = scope.type_ref(ty);
                let direct_ty = if optional {
                    format!("*{direct_ty}")
                } else {
                    direct_ty
                };
                (None, Some(name), Some(direct_ty))
            }
            _ => (None, None, None),
        };

    let is_websocket = matches!(
        op.meta.stream.kind,
        Some(xidl_parser::rest_hir::semantics::HttpStreamKind::Bidi)
    );
    let websocket_subprotocol = op
        .meta
        .websocket
        .as_ref()
        .and_then(|cfg| cfg.subprotocol.clone());
    let stream_in_ty = if body_params.is_empty() && !versioned_modules {
        "struct{}".to_string()
    } else {
        format!("{struct_prefix}StreamIn")
    };
    let stream_out_ty =
        if response_body_params.is_empty() && return_ty.is_none() && !versioned_modules {
            "struct{}".to_string()
        } else {
            format!("{struct_prefix}StreamOut")
        };
    let handshake_params = request_params
        .iter()
        .filter(|param| !matches!(param.source, ParamSource::Body))
        .cloned()
        .collect::<Vec<_>>();

    Ok(MethodMeta {
        doc: context.renderer.render_doc(op.meta.doc.as_deref())?,
        method_name: op.meta.name.to_case(Case::Pascal),
        struct_prefix,
        is_websocket,
        websocket_subprotocol,
        stream_in_ty,
        stream_out_ty,
        handshake_params,
        version_parameter,
        http_method,
        paths: op
            .meta
            .routes
            .iter()
            .map(|item| item.path.clone())
            .collect(),
        request_struct,
        request_body_struct,
        request_body_direct_field,
        request_body_direct_ty,
        response_struct,
        response_body_struct,
        response_body_direct_field,
        response_body_direct_ty,
        request_content_type: op
            .http
            .request
            .body
            .content_type
            .clone()
            .unwrap_or_default(),
        request_content_type_explicit: op.http.request.body.content_type_explicit,
        is_multipart_body,
        response_status: op.http.response.status.clone(),
        response_content_type: op
            .http
            .response
            .body
            .content_type
            .clone()
            .unwrap_or_default(),
        response_content_type_explicit: op.http.response.body.content_type_explicit,
        request_params,
        path_params,
        query_params,
        header_params,
        cookie_params,
        body_params,
        response_body_params,
        response_header_params,
        response_cookie_params,
        return_ty,
        exceptions: Vec::new(),
        stream_kind: op.meta.stream.kind,
        cors: op.meta.cors.clone(),
        security,
        basic_realm,
        deprecated: deprecated.deprecated,
        deprecated_since: deprecated.since,
        deprecated_after: deprecated.after,
        deprecated_note: deprecated.note,
    })
}

fn build_param_meta(op: &HttpOperation, p: &HttpSignatureParam, scope: GoScope<'_>) -> ParamMeta {
    let name = p.name.as_str();
    let optional = p.is_optional;
    let flatten = p.is_flatten;
    let request = &op.http.request;
    use xidl_parser::rest_hir::HttpParamKind;
    let requires_presence = [
        (&request.path, HttpParamKind::Path),
        (&request.query, HttpParamKind::Query),
        (&request.header, HttpParamKind::Header),
        (&request.cookie, HttpParamKind::Cookie),
    ]
    .into_iter()
    .flat_map(|(bindings, location)| bindings.iter().map(move |binding| (binding, location)))
    .find(|(binding, _)| binding.source_param == name)
    .map_or(!optional, |(binding, location)| {
        binding.requires_presence(location)
    });

    let (source, wire_name) =
        if let Some(b) = op.http.request.path.iter().find(|b| b.source_param == name) {
            (ParamSource::Path, b.wire_name.clone())
        } else if let Some(b) = op
            .http
            .request
            .query
            .iter()
            .find(|b| b.source_param == name)
        {
            (ParamSource::Query, b.wire_name.clone())
        } else if let Some(b) = op
            .http
            .request
            .header
            .iter()
            .find(|b| b.source_param == name)
        {
            (ParamSource::Header, b.wire_name.clone())
        } else if let Some(b) = op
            .http
            .request
            .cookie
            .iter()
            .find(|b| b.source_param == name)
        {
            (ParamSource::Cookie, b.wire_name.clone())
        } else {
            match &op.http.request.body.shape {
                HttpRequestBodyShape::Object { fields } => {
                    let wire = fields
                        .iter()
                        .find(|f| f.source_param == name)
                        .map(|f| f.field_name.clone())
                        .unwrap_or_else(|| name.to_string());
                    (ParamSource::Body, wire)
                }
                HttpRequestBodyShape::SingleValue { .. } => {
                    let is_text = matches!(
                        op.http.request.body.codec,
                        Some(xidl_parser::rest_hir::HttpBodyCodec::Text)
                    );
                    (
                        ParamSource::Body,
                        if flatten || is_text {
                            "".to_string()
                        } else {
                            name.to_string()
                        },
                    )
                }
                _ => (ParamSource::Body, "".to_string()),
            }
        };

    let multipart_kind =
        if matches!(source, ParamSource::Body) && op.http.request.body.is_multipart() {
            match &op.http.request.body.shape {
                HttpRequestBodyShape::Object { fields } => fields
                    .iter()
                    .find(|field| field.source_param == name)
                    .map(|field| field.resolved_multipart_kind().as_str()),
                _ => None,
            }
        } else {
            None
        };

    ParamMeta {
        doc: crate::generate::utils::doc::doc_lines(p.doc.as_deref()),
        field_name: name.to_case(Case::Pascal),
        raw_name: name.to_string(),
        wire_name,
        ty: scope.type_ref(&p.ty),
        optional,
        requires_presence,
        source,
        multipart_kind,
    }
}

fn build_response_param_meta(
    op: &HttpOperation,
    p: &HttpSignatureParam,
    scope: GoScope<'_>,
) -> ParamMeta {
    let name = p.name.as_str();
    let (source, wire_name) = if let Some(b) =
        op.http.response.header.iter().find(|b| match &b.source {
            HttpOutputSource::Param { name: n } => n == name,
            _ => false,
        }) {
        (ParamSource::Header, b.wire_name.clone())
    } else if let Some(b) = op.http.response.cookie.iter().find(|b| match &b.source {
        HttpOutputSource::Param { name: n } => n == name,
        _ => false,
    }) {
        (ParamSource::Cookie, b.wire_name.clone())
    } else {
        (ParamSource::Body, name.to_string())
    };

    ParamMeta {
        doc: crate::generate::utils::doc::doc_lines(p.doc.as_deref()),
        field_name: name.to_case(Case::Pascal),
        raw_name: name.to_string(),
        wire_name,
        ty: scope.type_ref(&p.ty),
        optional: p.is_optional,
        requires_presence: false,
        source,
        multipart_kind: None,
    }
}
