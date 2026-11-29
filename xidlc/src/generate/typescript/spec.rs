use crate::error::IdlcResult;
use crate::generate::typescript::definition::render_typescript;
use crate::generate::typescript::{TypescriptRender, TypescriptRenderOutput, TypescriptRenderer};
use xidl_parser::hir;

impl TypescriptRender for hir::Specification {
    fn render(
        &self,
        file_stem: &str,
        renderer: &TypescriptRenderer,
    ) -> IdlcResult<TypescriptRenderOutput> {
        render_typescript(self, file_stem, renderer)
    }
}
