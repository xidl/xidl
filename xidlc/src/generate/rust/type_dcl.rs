use crate::error::IdlcResult;
use crate::generate::rust::bitset_dcl::render_bitset_with_config;
use crate::generate::rust::struct_dcl::render_struct_with_config;
use crate::generate::rust::union_def::render_union_with_config;
use crate::generate::rust::util::{
    constr_type_scoped_name, rust_passthrough_attrs_from_annotations, typedef_json_with_resolver,
};
use crate::generate::rust::{RustRender, RustRenderOutput, RustRenderScope, RustRenderer};
use crate::generate::utils::doc_lines_from_annotations;
use serde_json::json;
use xidl_parser::hir;

impl RustRender for hir::TypeDcl {
    fn render(&self, renderer: &RustRenderer) -> IdlcResult<RustRenderOutput> {
        match self {
            hir::TypeDcl::ConstrTypeDcl(constr) => constr.render(renderer),
            hir::TypeDcl::TypedefDcl(typedef) => {
                render_typedef_with_config(typedef, renderer, RustRenderScope::default_in(&[]))
            }
            hir::TypeDcl::NativeDcl(native) => {
                let ctx = renderer.enrich_ctx(
                    json!({
                    "name": crate::generate::rust::util::rust_ident(&native.decl.0),
                    "rust_attrs": rust_passthrough_attrs_from_annotations(&native.annotations),
                    }),
                    &doc_lines_from_annotations(&native.annotations),
                );
                renderer.render_source_template("native.rs.j2", &ctx)
            }
        }
    }
}

impl RustRender for hir::TypedefDcl {
    fn render(&self, renderer: &RustRenderer) -> IdlcResult<RustRenderOutput> {
        render_typedef_with_config(self, renderer, RustRenderScope::default_in(&[]))
    }
}

pub(crate) fn render_typedef_with_config(
    def: &hir::TypedefDcl,
    renderer: &RustRenderer,
    scope: RustRenderScope<'_>,
) -> IdlcResult<RustRenderOutput> {
    let mut out = RustRenderOutput::default();
    let doc = doc_lines_from_annotations(&def.annotations);
    match &def.ty {
        hir::TypedefType::TypeSpec(ty) => {
            for decl in &def.decl {
                let base = renderer.type_name_with_resolver(ty, scope.resolver)?;
                let mut typedef = typedef_json_with_resolver(&base, decl, scope.resolver);
                typedef["rust_attrs"] = json!(typedef_attrs(def, renderer, scope.module_path));
                let ctx = renderer.enrich_ctx(typedef, &doc);
                out.extend(renderer.render_source_template("typedef.rs.j2", &ctx)?);
            }
        }
        hir::TypedefType::ConstrTypeDcl(constr) => {
            let rendered = match constr {
                hir::ConstrTypeDcl::StructDcl(def) => {
                    render_struct_with_config(def, renderer, scope)?
                }
                hir::ConstrTypeDcl::UnionDef(def) => {
                    render_union_with_config(def, renderer, scope)?
                }
                hir::ConstrTypeDcl::EnumDcl(def) => def.render(renderer)?,
                hir::ConstrTypeDcl::BitsetDcl(def) => {
                    render_bitset_with_config(def, renderer, scope)?
                }
                hir::ConstrTypeDcl::BitmaskDcl(def) => def.render(renderer)?,
                hir::ConstrTypeDcl::StructForwardDcl(_)
                | hir::ConstrTypeDcl::UnionForwardDcl(_) => RustRenderOutput::default(),
            };
            out.extend(rendered);
            let base = scope.resolve_type(&constr_type_scoped_name(constr));
            for decl in &def.decl {
                let mut typedef = typedef_json_with_resolver(&base, decl, scope.resolver);
                typedef["rust_attrs"] = json!(typedef_attrs(def, renderer, scope.module_path));
                let ctx = renderer.enrich_ctx(typedef, &doc);
                out.extend(renderer.render_source_template("typedef.rs.j2", &ctx)?);
            }
        }
    }
    Ok(out)
}

/// Passthrough attributes plus the alias's `deprecated` reference flag.
fn typedef_attrs(
    def: &hir::TypedefDcl,
    renderer: &RustRenderer,
    module_path: &[String],
) -> Vec<String> {
    let mut attrs = rust_passthrough_attrs_from_annotations(&def.annotations);
    if renderer
        .deprecated()
        .typedef_references_deprecated(module_path, def)
    {
        attrs.push("allow(deprecated)".to_string());
    }
    attrs
}
