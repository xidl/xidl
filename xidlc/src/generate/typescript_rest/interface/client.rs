use super::super::model::ClientClassContext;
use super::super::renderer::TypescriptRestRenderer;
use crate::error::IdlcResult;

pub(super) fn render(
    renderer: &TypescriptRestRenderer,
    context: &ClientClassContext,
) -> IdlcResult<String> {
    renderer.render_template("client_class.ts.j2", context)
}
