use crate::error::IdlcResult;
use crate::generate::rust::util::rust_ident;
use crate::generate::rust_axum::interface::{
    ParamContext, ParamSource, RenderEnv,
    interface_annotations::serde_rename,
    interface_method_support::{
        TransportParamTypeInput, param_source_code, path_param_template_name, transport_param_type,
    },
    interface_types::{
        cookie_item_is_primitive, cookie_item_is_string, header_item_is_primitive,
        header_item_is_string,
    },
};
use crate::generate::rust_axum::transport::{
    TransportDirection, TransportTracker, decode_expr, encode_expr,
};
use xidl_parser::hir::TypeSpec;
use xidl_parser::rest_hir::{
    HttpOperation, HttpOutputSource, HttpRequestBodyShape, HttpSignatureParam,
};

#[derive(Default)]
pub(crate) struct MethodParams {
    pub(crate) params: Vec<String>,
    pub(crate) param_names: Vec<String>,
    /// Doc bullets for parameters that carry `@deprecated`.
    pub(crate) deprecated_param_notes: Vec<String>,
    pub(crate) server_params: Vec<String>,
    pub(crate) server_param_names: Vec<String>,
    pub(crate) path_params: Vec<ParamContext>,
    pub(crate) query_params: Vec<ParamContext>,
    pub(crate) header_params: Vec<ParamContext>,
    pub(crate) cookie_params: Vec<ParamContext>,
    pub(crate) body_params: Vec<ParamContext>,
    pub(crate) request_params: Vec<ParamContext>,
    pub(crate) response_params: Vec<ParamContext>,
    pub(crate) response_body_params: Vec<ParamContext>,
    pub(crate) response_header_params: Vec<ParamContext>,
    pub(crate) response_cookie_params: Vec<ParamContext>,
}

struct ParamBuildInput<'a> {
    sig_param: &'a HttpSignatureParam,
    wire_ty: &'a TypeSpec,
    name: &'a str,
    wire_name: &'a str,
    path_template_name: String,
    inner_ty: &'a str,
    source: ParamSource,
    multipart_kind: Option<&'static str>,
    optional: bool,
    flatten: bool,
    serde_name: Option<String>,
}

/// Inputs for collecting one HTTP operation's rendered parameters.
pub(crate) struct MethodParamInput<'a, 'b> {
    /// Projected HTTP operation.
    pub(crate) http_op: &'a HttpOperation,
    /// Primary route the operation is rendered for.
    pub(crate) path: &'a str,
    /// Transport tracker shared by the interface render.
    pub(crate) transport: &'b mut TransportTracker,
    /// Render environment for this interface.
    pub(crate) env: RenderEnv<'a>,
    /// Parameter collections populated by the call.
    pub(crate) params: &'b mut MethodParams,
}

pub(crate) fn collect_method_params(input: MethodParamInput<'_, '_>) -> IdlcResult<()> {
    let MethodParamInput {
        http_op,
        path,
        transport,
        env,
        params,
    } = input;
    for p in &http_op.signature.params {
        let name = rust_ident(&p.name);
        let optional = p.is_optional;
        let flatten = p.is_flatten;
        let inner_ty = env.axum_type(&p.ty)?;
        let ty = env.render_param_type(&p.ty, optional)?;

        // Input
        use xidl_parser::rest_hir::HttpSignatureParamDirection as Dir;
        if matches!(p.direction, Dir::In | Dir::InOut) {
            let (source, wire_name) = find_input_binding(http_op, &p.name, flatten);
            let source_enum = match source {
                xidl_parser::rest_hir::HttpParamKind::Path => ParamSource::Path,
                xidl_parser::rest_hir::HttpParamKind::Query => ParamSource::Query,
                xidl_parser::rest_hir::HttpParamKind::Header => ParamSource::Header,
                xidl_parser::rest_hir::HttpParamKind::Cookie => ParamSource::Cookie,
                _ => ParamSource::Body,
            };

            params.params.push(format!("{name}: {ty}"));
            params.param_names.push(name.clone());
            params.server_params.push(format!("{name}: {ty}"));
            params.server_param_names.push(name.clone());
            if let Some(info) = &p.deprecated {
                params
                    .deprecated_param_notes
                    .push(format!("- `{name}`: {}", info.note()));
            }

            let serde_name = if matches!(source_enum, ParamSource::Body) {
                if wire_name.is_empty() {
                    None
                } else {
                    Some(wire_name.clone())
                }
            } else {
                Some(wire_name.clone())
            };

            let multipart_kind =
                TransportParamTypeInput::multipart_part_kind(http_op, source_enum, &p.name);

            let ctx = build_param_context(
                ParamBuildInput {
                    sig_param: p,
                    wire_ty: http_op
                        .http
                        .request
                        .query
                        .iter()
                        .chain(&http_op.http.request.header)
                        .chain(&http_op.http.request.cookie)
                        .find(|binding| binding.source_param == p.name)
                        .map(|binding| &binding.ty)
                        .unwrap_or(&p.ty),
                    name: &name,
                    wire_name: &wire_name,
                    path_template_name: path_param_template_name(path, source_enum, &wire_name),
                    inner_ty: &inner_ty,
                    source: source_enum,
                    multipart_kind,
                    optional,
                    flatten,
                    serde_name: serde_name.and_then(|sn| serde_rename(&sn, &name)),
                },
                transport,
                env,
            )?;
            params.request_params.push(ctx.clone());
            match source_enum {
                ParamSource::Path => params.path_params.push(ctx),
                ParamSource::Query => params.query_params.push(ctx),
                ParamSource::Header => params.header_params.push(ctx),
                ParamSource::Cookie => params.cookie_params.push(ctx),
                ParamSource::Body => params.body_params.push(ctx),
            }
        }

        // Output
        if matches!(p.direction, Dir::Out | Dir::InOut) {
            let (source, wire_name) = find_output_binding(http_op, &p.name);
            let source_enum = match source {
                xidl_parser::rest_hir::HttpParamKind::Header => ParamSource::Header,
                xidl_parser::rest_hir::HttpParamKind::Cookie => ParamSource::Cookie,
                _ => ParamSource::Body,
            };

            let response_ctx = build_param_context(
                ParamBuildInput {
                    sig_param: p,
                    wire_ty: &p.ty,
                    name: &name,
                    wire_name: &wire_name,
                    path_template_name: String::new(),
                    inner_ty: &inner_ty,
                    source: source_enum,
                    multipart_kind: None,
                    optional,
                    flatten: false,
                    serde_name: serde_rename(&p.name, &name),
                },
                transport,
                env,
            )?;

            match source_enum {
                ParamSource::Header => params.response_header_params.push(response_ctx.clone()),
                ParamSource::Cookie => params.response_cookie_params.push(response_ctx.clone()),
                _ => params.response_body_params.push(response_ctx.clone()),
            }
            params.response_params.push(response_ctx);
        }
    }
    Ok(())
}

pub(super) fn find_input_binding(
    op: &HttpOperation,
    name: &str,
    flatten: bool,
) -> (xidl_parser::rest_hir::HttpParamKind, String) {
    use xidl_parser::rest_hir::HttpParamKind as Kind;
    if let Some(b) = op.http.request.path.iter().find(|b| b.source_param == name) {
        return (Kind::Path, b.wire_name.clone());
    }
    if let Some(b) = op
        .http
        .request
        .query
        .iter()
        .find(|b| b.source_param == name)
    {
        return (Kind::Query, b.wire_name.clone());
    }
    if let Some(b) = op
        .http
        .request
        .header
        .iter()
        .find(|b| b.source_param == name)
    {
        return (Kind::Header, b.wire_name.clone());
    }
    if let Some(b) = op
        .http
        .request
        .cookie
        .iter()
        .find(|b| b.source_param == name)
    {
        return (Kind::Cookie, b.wire_name.clone());
    }

    match &op.http.request.body.shape {
        HttpRequestBodyShape::SingleValue {
            source_param,
            flatten: f,
            ..
        } if source_param == name => {
            let is_text = matches!(
                op.http.request.body.codec,
                Some(xidl_parser::rest_hir::HttpBodyCodec::Text)
            );
            (
                Kind::Body,
                if *f || is_text {
                    "".to_string()
                } else {
                    name.to_string()
                },
            )
        }
        HttpRequestBodyShape::Object { fields } => {
            if let Some(f) = fields.iter().find(|f| f.source_param == name) {
                (Kind::Body, f.field_name.clone())
            } else {
                (Kind::Body, name.to_string())
            }
        }
        _ => (
            Kind::Body,
            if flatten {
                "".to_string()
            } else {
                name.to_string()
            },
        ),
    }
}

pub(super) fn find_output_binding(
    op: &HttpOperation,
    name: &str,
) -> (xidl_parser::rest_hir::HttpParamKind, String) {
    use xidl_parser::rest_hir::HttpParamKind as Kind;
    let has_name =
        |s: &HttpOutputSource| matches!(s, HttpOutputSource::Param { name: n } if n == name);
    if let Some(b) = op.http.response.header.iter().find(|b| has_name(&b.source)) {
        return (Kind::Header, b.wire_name.clone());
    }
    if let Some(b) = op.http.response.cookie.iter().find(|b| has_name(&b.source)) {
        return (Kind::Cookie, b.wire_name.clone());
    }
    (Kind::Body, name.to_string())
}

fn map_expr(
    expr: &str,
    is_opt: bool,
    f: impl FnOnce(&str) -> IdlcResult<String>,
) -> IdlcResult<String> {
    if !is_opt {
        return f(expr);
    }
    let v = f("value")?;
    Ok(if v == "value" {
        expr.to_string()
    } else {
        format!("{expr}.map(|value| {v})")
    })
}

fn build_param_context(
    input: ParamBuildInput<'_>,
    transport: &mut TransportTracker,
    env: RenderEnv<'_>,
) -> IdlcResult<ParamContext> {
    let resolved_wire = input
        .multipart_kind
        .map(|_| env.scope().resolve_alias(input.wire_ty));
    let effective_wire = resolved_wire.as_ref().unwrap_or(input.wire_ty);
    let item = match effective_wire {
        TypeSpec::SequenceType(sequence) => sequence.ty.as_ref(),
        ty => ty,
    };
    let in_item_ty = transport.map_type(item, TransportDirection::In, env.scope())?;
    let out_item_ty = transport.map_type(item, TransportDirection::Out, env.scope())?;
    let in_base_ty = transport_param_type(
        TransportParamTypeInput {
            ty: &input.sig_param.ty,
            optional: false,
            direction: TransportDirection::In,
        },
        transport,
        env,
    )?;
    let is_floating = TransportParamTypeInput::wire_is_floating(
        effective_wire,
        input.multipart_kind.is_some(),
        env,
    );
    Ok(ParamContext {
        in_item_ty,
        out_item_ty,
        name: input.name.to_string(),
        raw_name: input.sig_param.name.clone(),
        wire_name: input.wire_name.to_string(),
        path_template_name: input.path_template_name,
        ty: env.render_param_type(&input.sig_param.ty, input.optional)?,
        in_ty: transport_param_type(
            TransportParamTypeInput {
                ty: &input.sig_param.ty,
                optional: input.optional,
                direction: TransportDirection::In,
            },
            transport,
            env,
        )?,
        in_base_ty,
        out_ty: transport_param_type(
            TransportParamTypeInput {
                ty: &input.sig_param.ty,
                optional: input.optional,
                direction: TransportDirection::Out,
            },
            transport,
            env,
        )?,
        source: param_source_code(input.source),
        multipart_kind: input.multipart_kind,
        serde_rename: input.serde_name,
        is_sequence: matches!(effective_wire, TypeSpec::SequenceType(_)),
        is_bounded_sequence: matches!(effective_wire, TypeSpec::SequenceType(sequence) if sequence.len.is_some()),

        is_floating,
        header_item_ty: env.header_item_ty(input.wire_ty)?,
        header_item_is_string: header_item_is_string(input.wire_ty),
        header_item_is_primitive: header_item_is_primitive(input.wire_ty),
        cookie_item_ty: env.cookie_item_ty(input.wire_ty)?,
        cookie_item_is_string: cookie_item_is_string(input.wire_ty),
        cookie_item_is_primitive: cookie_item_is_primitive(input.wire_ty),
        optional: input.optional,
        inner_ty: input.inner_ty.to_string(),
        flatten: input.flatten,
        in_expr: map_expr(input.name, input.optional, |e| {
            decode_expr(e, &input.sig_param.ty, env.scope(), env.renderer)
        })?,
        out_expr: map_expr(input.name, input.optional, |e| {
            encode_expr(e, &input.sig_param.ty, env.scope(), env.renderer)
        })?,
        field_in_expr: map_expr(&format!("value.{}", input.name), input.optional, |e| {
            decode_expr(e, &input.sig_param.ty, env.scope(), env.renderer)
        })?,
        field_out_expr: map_expr(&format!("value.{}", input.name), input.optional, |e| {
            encode_expr(e, &input.sig_param.ty, env.scope(), env.renderer)
        })?,
        value_in_expr: map_expr("value", input.optional, |e| {
            decode_expr(e, &input.sig_param.ty, env.scope(), env.renderer)
        })?,
        body_in_expr: map_expr("body", input.optional, |e| {
            decode_expr(e, &input.sig_param.ty, env.scope(), env.renderer)
        })?,
        resp_out_expr: map_expr("resp_value", input.optional, |e| {
            encode_expr(e, &input.sig_param.ty, env.scope(), env.renderer)
        })?,
    })
}
