use crate::error::IdlcResult;
use crate::generate::go_rest::{GoRestRenderer, ParamMeta, ParamSource};

use super::definition_templates::{
    EncodeTemplate, RequestBindTemplate, ResponseCookieDecodeTemplate, ResponseEncodeInput,
    ResponseEncodeTemplate, ResponseHeaderDecodeTemplate,
};

pub(crate) fn emit_request_bind(
    out: &mut String,
    param: &ParamMeta,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    if matches!(param.source, ParamSource::Body) {
        return Ok(());
    }
    let field = format!("req.{}", param.field_name);
    out.push_str(&renderer.render_template(
        "request_bind.go.j2",
        &RequestBindTemplate {
            field: &field,
            wire_name: &param.wire_name,
            source_kind: source_kind(param.source),
            requires_presence: param.requires_presence,
        },
    )?);
    out.push('\n');
    Ok(())
}

pub(crate) fn emit_query_encode(
    out: &mut String,
    param: &ParamMeta,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    emit_encode(out, param, "query_encode.go.j2", renderer)
}

pub(crate) fn emit_header_encode(
    out: &mut String,
    param: &ParamMeta,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    emit_encode(out, param, "header_encode.go.j2", renderer)
}

pub(crate) fn emit_cookie_encode(
    out: &mut String,
    param: &ParamMeta,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    emit_encode(out, param, "cookie_encode.go.j2", renderer)
}

pub(crate) fn emit_response_header_encode(
    out: &mut String,
    param: &ParamMeta,
    value: &str,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    let field = format!("{value}.{}", param.field_name);
    emit_response_encode(
        out,
        param,
        ResponseEncodeInput {
            field: &field,
            template: "response_header_encode.go.j2",
        },
        renderer,
    )
}

pub(crate) fn emit_response_cookie_encode(
    out: &mut String,
    param: &ParamMeta,
    value: &str,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    let field = format!("{value}.{}", param.field_name);
    emit_response_encode(
        out,
        param,
        ResponseEncodeInput {
            field: &field,
            template: "response_cookie_encode.go.j2",
        },
        renderer,
    )
}

pub(crate) fn emit_response_header_decode(
    out: &mut String,
    param: &ParamMeta,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    let field = format!("out.{}", param.field_name);
    out.push_str(&renderer.render_template(
        "response_header_decode.go.j2",
        &ResponseHeaderDecodeTemplate {
            wire_name: &param.wire_name,
            field: &field,
            ty: &param.ty,
        },
    )?);
    out.push('\n');
    Ok(())
}

pub(crate) fn emit_response_cookie_decode(
    out: &mut String,
    param: &ParamMeta,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    out.push_str(&renderer.render_template(
        "response_cookie_decode.go.j2",
        &ResponseCookieDecodeTemplate {
            wire_name: &param.wire_name,
            field_name: &param.field_name,
            ty: &param.ty,
        },
    )?);
    out.push('\n');
    Ok(())
}

fn emit_encode(
    out: &mut String,
    param: &ParamMeta,
    template: &str,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    let field = format!("req.{}", param.field_name);
    out.push_str(&renderer.render_template(
        template,
        &EncodeTemplate {
            wire_name: &param.wire_name,
            field: &field,
            ty: &param.ty,
            optional: param.optional,
        },
    )?);
    out.push('\n');
    Ok(())
}

fn emit_response_encode(
    out: &mut String,
    param: &ParamMeta,
    input: ResponseEncodeInput<'_>,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    out.push_str(&renderer.render_template(
        input.template,
        &ResponseEncodeTemplate {
            wire_name: &param.wire_name,
            field: input.field,
            ty: &param.ty,
            optional: param.optional,
        },
    )?);
    out.push('\n');
    Ok(())
}

fn source_kind(source: ParamSource) -> &'static str {
    match source {
        ParamSource::Path => "Path",
        ParamSource::Query => "Query",
        ParamSource::Header => "Header",
        ParamSource::Cookie => "Cookie",
        ParamSource::Body => "Body",
    }
}
