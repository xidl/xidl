use crate::error::IdlcResult;
use crate::generate::rust::util::{render_const_with_resolver, rust_const_type_with_resolver};
use crate::generate::rust::{RustRender, RustRenderOutput, RustRenderScope, RustRenderer};
use serde_json::json;
use xidl_parser::hir;

impl RustRender for hir::ConstDcl {
    fn render(&self, renderer: &RustRenderer) -> IdlcResult<RustRenderOutput> {
        renderer.render_const_in_scope(self, RustRenderScope::default_in(&[]))
    }
}

impl RustRenderer {
    pub(crate) fn render_const_in_scope(
        &self,
        def: &hir::ConstDcl,
        scope: RustRenderScope<'_>,
    ) -> IdlcResult<RustRenderOutput> {
        let ty = rust_const_type_with_resolver(&def.ty, scope.resolver);
        let value = self
            .integer_constant(def, scope.resolver)?
            .unwrap_or_else(|| render_const_with_resolver(&def.value, scope.resolver));
        let ctx = self.with_ident(
            json!({
                "ty": ty,
                "value": value,
            }),
            &def.ident,
        );
        self.render_source_template("const.rs.j2", &ctx)
    }
}
