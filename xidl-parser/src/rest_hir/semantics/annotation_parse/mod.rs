use crate::hir;
use convert_case::{Case, Casing};

#[cfg(test)]
mod tests;

pub(super) fn render_const_expr(expr: &hir::ConstExpr) -> String {
    expr.render_with(&|value| {
        let parts = value
            .name
            .iter()
            .map(|part| part.to_case(Case::Snake))
            .collect::<Vec<_>>()
            .join("::");
        if value.is_root {
            format!("::{parts}")
        } else {
            parts
        }
    })
}
