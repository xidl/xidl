mod definition_attr;
mod definition_names;
mod definition_render;
mod definition_support;
mod definition_templates;
mod definition_type_render;
mod definition_types;
mod union;

use crate::error::IdlcResult;
use xidl_parser::hir;

pub(crate) use self::definition_names::{
    go_capitalize, go_export_name, go_field_name, is_package_identifier,
};
pub(crate) use self::definition_types::{
    constr_type_name, go_const_type, go_literal, go_type, render_const_expr,
};
use super::GoRenderContext;

pub(crate) fn render_spec(
    ctx: &mut GoRenderContext,
    spec: &hir::Specification,
) -> IdlcResult<Vec<String>> {
    let mut blocks = Vec::new();
    for def in &spec.0 {
        let mut body = String::new();
        std::mem::swap(&mut body, &mut ctx.body);
        render_definition(ctx, def, &[])?;
        let block = std::mem::take(&mut ctx.body);
        ctx.body = body;
        if !block.is_empty() {
            blocks.push(block);
        }
    }
    Ok(blocks)
}

fn render_definition(
    ctx: &mut GoRenderContext,
    def: &hir::Definition,
    prefix: &[String],
) -> IdlcResult<()> {
    match def {
        hir::Definition::ModuleDcl(module) => {
            let mut next = prefix.to_vec();
            next.push(module.ident.clone());
            for def in &module.definition {
                render_definition(ctx, def, &next)?;
            }
        }
        hir::Definition::TypeDcl(ty) => definition_type_render::render_type_dcl(ctx, ty, prefix)?,
        hir::Definition::ConstDcl(const_dcl) => {
            definition_render::render_const(ctx, const_dcl, prefix)?
        }
        hir::Definition::ExceptDcl(except) => {
            definition_type_render::render_exception(ctx, except, prefix)?
        }
        hir::Definition::InterfaceDcl(interface) => {
            definition_render::render_interface(ctx, interface, prefix)?;
        }
        _ => {}
    }
    Ok(())
}
