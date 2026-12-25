use crate::error::IdlcResult;
use crate::generate::go_rest::{GoRestRenderer, MethodMeta, ParamMeta};

use super::definition_templates::{FormatPathReplacement, FormatPathTemplate};

pub(crate) fn render_format_path_fn(
    out: &mut String,
    method: &MethodMeta,
    renderer: &GoRestRenderer,
) -> IdlcResult<()> {
    let raw = method
        .paths
        .first()
        .cloned()
        .unwrap_or_else(|| "/".to_string());
    let replacements = method
        .path_params
        .iter()
        .map(|param| FormatPathReplacement {
            replacement: format!("{{{}}}", param.wire_name),
            replacement_catchall: format!("{{*{}}}", param.wire_name),
            expr: path_param_expr(param),
        })
        .collect();
    out.push_str(&renderer.render_template(
        "format_path.go.j2",
        &FormatPathTemplate {
            struct_prefix: &method.struct_prefix,
            request_struct: &method.request_struct,
            raw_path: &raw,
            trim_query_template: raw.contains("{?"),
            replacements,
        },
    )?);
    Ok(())
}

fn path_param_expr(param: &ParamMeta) -> String {
    format!("req.{}", param.field_name)
}
