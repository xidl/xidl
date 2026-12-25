//! Deterministic rendering of HIR type and declarator facts for version maps.

use crate::hir::{self, TypeSpec, printer::IdlPrinter};
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

pub(super) fn render_switch_type(value: &hir::SwitchTypeSpec) -> String {
    IdlPrinter::render_switch_type(value)
}

pub(super) fn render_bitfield_type(value: &hir::BitFieldType) -> String {
    match value {
        hir::BitFieldType::Bool => "boolean",
        hir::BitFieldType::Octec => "octet",
        hir::BitFieldType::SignedInt => "signed int",
        hir::BitFieldType::UnsignedInt => "unsigned int",
    }
    .to_string()
}

pub(super) fn render_scoped_name(value: &hir::ScopedName) -> String {
    IdlPrinter::render_scoped(value)
}

pub(super) fn declarator_facts(value: &hir::Declarator) -> BTreeMap<String, Value> {
    match value {
        hir::Declarator::SimpleDeclarator(value) => {
            BTreeMap::from([("name".to_string(), Value::String(value.0.clone()))])
        }
        hir::Declarator::ArrayDeclarator(value) => BTreeMap::from([
            ("name".to_string(), Value::String(value.ident.clone())),
            ("array".to_string(), Value::Bool(true)),
            (
                "lengths".to_string(),
                Value::Array(
                    value
                        .len
                        .iter()
                        .map(|len| render_const_expr(&len.0))
                        .map(Value::String)
                        .collect(),
                ),
            ),
        ]),
    }
}

pub(super) fn render_element_type(value: &hir::ElementSpecTy) -> String {
    match value {
        hir::ElementSpecTy::TypeSpec(value) => render_type(value),
        hir::ElementSpecTy::ConstrTypeDcl(value) => value.ident().to_string(),
    }
}

pub(crate) fn render_type(value: &TypeSpec) -> String {
    IdlPrinter::render_type(value)
}

fn render_const_expr(value: &hir::ConstExpr) -> String {
    IdlPrinter::render_expr(value)
}

pub(super) fn join(parent: &str, ident: &str) -> String {
    if parent.is_empty() {
        ident.to_string()
    } else {
        format!("{parent}::{ident}")
    }
}
