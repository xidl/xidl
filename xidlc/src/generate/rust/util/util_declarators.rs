use crate::generate::rust::RustScopedNameResolver;
use crate::generate::rust::util::{render_const_with_resolver, rust_ident};
use crate::generate::utils::declarator_name;
use serde_json::json;
use xidl_parser::hir;

pub(crate) fn array_type(base: &str, dims: &[String]) -> String {
    let mut out = base.to_string();
    for dim in dims.iter().rev() {
        out = format!("[{}; {}]", out, dim);
    }
    out
}

pub(crate) fn declarator_dims_with_resolver(
    decl: &hir::Declarator,
    resolver: &dyn RustScopedNameResolver,
) -> Vec<String> {
    match decl {
        hir::Declarator::SimpleDeclarator(_) => Vec::new(),
        hir::Declarator::ArrayDeclarator(value) => value
            .len
            .iter()
            .map(|len| render_const_with_resolver(&len.0, resolver))
            .collect(),
    }
}

pub(crate) fn typedef_json_with_resolver(
    base: &str,
    decl: &hir::Declarator,
    resolver: &dyn RustScopedNameResolver,
) -> serde_json::Value {
    let name = rust_ident(declarator_name(decl));
    let dims = declarator_dims_with_resolver(decl, resolver);
    let ty = if dims.is_empty() {
        base.to_string()
    } else {
        array_type(base, &dims)
    };
    json!({ "ty": ty, "name": name })
}

pub(crate) fn constr_type_scoped_name(constr: &hir::ConstrTypeDcl) -> hir::ScopedName {
    let ident = match constr {
        hir::ConstrTypeDcl::StructForwardDcl(def) => def.ident.clone(),
        hir::ConstrTypeDcl::StructDcl(def) => def.ident.clone(),
        hir::ConstrTypeDcl::EnumDcl(def) => def.ident.clone(),
        hir::ConstrTypeDcl::UnionForwardDcl(def) => def.ident.clone(),
        hir::ConstrTypeDcl::UnionDef(def) => def.ident.clone(),
        hir::ConstrTypeDcl::BitsetDcl(def) => def.ident.clone(),
        hir::ConstrTypeDcl::BitmaskDcl(def) => def.ident.clone(),
    };
    hir::ScopedName {
        name: vec![ident],
        is_root: false,
    }
}
