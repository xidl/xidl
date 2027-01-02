use crate::error::IdlcResult;
use crate::generate::go::GoRenderContext;
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct ConstTemplate {
    pub(super) name: String,
    pub(super) ty: String,
    pub(super) value: String,
}

#[derive(Serialize)]
pub(super) struct TypeDeclTemplate {
    pub(super) name: String,
    pub(super) ty: String,
    pub(super) alias: bool,
}

#[derive(Serialize)]
pub(super) struct FieldTemplate {
    pub(super) name: String,
    pub(super) ty: String,
    pub(super) tag: String,
}

#[derive(Serialize)]
pub(super) struct StructTemplate {
    pub(super) name: String,
    pub(super) embed: String,
    pub(super) fields: String,
}

#[derive(Serialize)]
pub(super) struct EmptyStructTemplate {
    pub(super) name: String,
}

#[derive(Serialize)]
pub(super) struct ExceptionTemplate {
    pub(super) doc: Vec<String>,
    pub(super) name: String,
    pub(super) fields: String,
}

#[derive(Serialize)]
pub(super) struct EnumMemberTemplate {
    pub(super) name: String,
    pub(super) enum_name: String,
    pub(super) wire_name: String,
}

#[derive(Serialize)]
pub(super) struct EnumTemplate {
    pub(super) name: String,
    pub(super) members: String,
    pub(super) values: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct MethodTemplate {
    pub(super) name: String,
    pub(super) request_name: String,
    pub(super) response_name: String,
}

#[derive(Serialize)]
pub(super) struct InterfaceTemplate {
    pub(super) name: String,
    pub(super) methods: String,
}

#[derive(Serialize)]
pub(super) struct OperationTypesTemplate {
    pub(super) request: StructTemplate,
    pub(super) response: StructTemplate,
}

#[derive(Serialize)]
struct RenderedFieldTemplate {
    name: String,
    ty: String,
    tag: String,
    json_tag: String,
}

impl RenderedFieldTemplate {
    fn from_field(field: FieldTemplate, stdlib_json: bool) -> Self {
        let json_tag = if stdlib_json {
            Self::to_stdlib_json_tag(&field.tag)
        } else {
            String::new()
        };
        Self {
            name: field.name,
            ty: field.ty,
            tag: field.tag,
            json_tag,
        }
    }

    fn to_stdlib_json_tag(tag: &str) -> String {
        if tag == "-" {
            return "-".to_string();
        }
        let parts: Vec<&str> = tag.split(',').collect();
        let Some((&wire, opts)) = parts.split_first() else {
            return String::new();
        };
        let mut out = wire.to_string();
        for opt in opts {
            if *opt == "omitempty" {
                out.push_str(",omitempty");
            }
        }
        out
    }
}

pub(super) fn render_field_block(
    ctx: &GoRenderContext,
    fields: Vec<FieldTemplate>,
) -> IdlcResult<String> {
    let stdlib_json = ctx.stdlib_json();
    let mut rendered = String::new();
    for field in fields {
        let view = RenderedFieldTemplate::from_field(field, stdlib_json);
        rendered.push_str(&ctx.render_template("field.go.j2", &view)?);
    }
    Ok(rendered)
}

pub(super) fn render_method_block(
    ctx: &GoRenderContext,
    methods: &[MethodTemplate],
) -> IdlcResult<String> {
    let mut rendered = String::new();
    for method in methods {
        rendered.push_str(&ctx.render_template("method.go.j2", method)?);
    }
    Ok(rendered)
}

pub(super) fn render_enum_member_block(
    ctx: &GoRenderContext,
    members: Vec<EnumMemberTemplate>,
) -> IdlcResult<String> {
    let mut rendered = String::new();
    for member in members {
        rendered.push_str(&ctx.render_template("enum_member.go.j2", &member)?);
    }
    Ok(rendered)
}
