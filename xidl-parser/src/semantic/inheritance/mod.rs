//! Single-base struct inheritance and its flattened wire shape.

mod bindings;

#[cfg(test)]
mod tests;

use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::hir::{
    Annotation, ConstrTypeDcl, Declaration, DeclarationNames, Definition, ElementSpecTy, Member,
    ScopedName, Specification, StructDcl, TypeDcl,
};
use crate::hir::{effective_wire_name, field_rename};
use std::collections::{BTreeMap, BTreeSet};

/// Validates single-base struct inheritance and flattens inherited wire members.
pub(crate) struct StructInheritance;

impl StructInheritance {
    /// Collects all struct inheritance violations across `spec` into `bag`.
    pub(crate) fn collect_diagnostics(
        spec: &Specification,
        bag: &mut DiagnosticBag,
    ) -> BTreeMap<String, Vec<Member>> {
        let structs = collect_structs(&spec.0);
        let names = DeclarationNames::collect(&spec.0);
        flatten(&structs, &names, bag)
    }
}

fn collect_structs(defs: &[Definition]) -> BTreeMap<String, &StructDcl> {
    let mut out = BTreeMap::new();
    DeclarationNames::walk(defs, "", &mut |path, declaration| {
        if let Declaration::Constructed(ConstrTypeDcl::StructDcl(def)) = declaration {
            out.insert(path.to_owned(), def);
        }
    });
    out
}

fn flatten(
    structs: &BTreeMap<String, &StructDcl>,
    names: &DeclarationNames,
    bag: &mut DiagnosticBag,
) -> BTreeMap<String, Vec<Member>> {
    let mut out = BTreeMap::new();
    for key in structs.keys() {
        let mut chain = Vec::new();
        let mut cursor = Some(key.clone());
        let mut chain_ok = true;
        while let Some(current) = cursor {
            if chain.iter().any(|seen| seen == &current) {
                push_error(
                    bag,
                    key,
                    format!("struct inheritance cycle includes '{current}' (from '{key}')"),
                );
                chain_ok = false;
                break;
            }
            let Some(def) = structs.get(&current) else {
                push_error(
                    bag,
                    key,
                    format!("struct '{key}' inherits '{current}', which is not a complete struct"),
                );
                chain_ok = false;
                break;
            };
            match parent_of(&current, def, structs) {
                Ok(next) => {
                    cursor = next;
                    chain.push(current);
                }
                Err(message) => {
                    push_error(bag, &current, message);
                    chain_ok = false;
                    break;
                }
            }
        }
        if !chain_ok {
            continue;
        }
        let mut inherited = Vec::new();
        for ancestor in chain.iter().skip(1).rev() {
            let def = structs[ancestor];
            let binding = bindings::MemberBinding::new(names, scope_of(ancestor));
            for member in &def.member {
                let mut member = member.clone();
                binding.bind(&mut member);
                inherited.extend(wire_named_members(&member, &def.annotations));
            }
        }
        validate_duplicates(key, structs[key], &inherited, bag);
        out.insert(key.clone(), inherited);
    }
    out
}

fn parent_of(
    key: &str,
    def: &StructDcl,
    structs: &BTreeMap<String, &StructDcl>,
) -> Result<Option<String>, String> {
    let Some(parent) = def.parent.first() else {
        return Ok(None);
    };
    if def.parent.len() > 1 {
        return Err(format!(
            "struct '{}' inherits {} structs; XIDL supports one base struct",
            key,
            def.parent.len()
        ));
    }
    let scope = scope_of(key);
    resolve(&scope, parent, structs).map(Some).ok_or_else(|| {
        format!(
            "struct '{key}' inherits '{}', which is not a complete struct",
            parent.name.join("::")
        )
    })
}

fn validate_duplicates(key: &str, def: &StructDcl, inherited: &[Member], bag: &mut DiagnosticBag) {
    let mut inherited_names = BTreeSet::new();
    for member in inherited {
        if crate::hir::is_skipped(&member.annotations) {
            continue;
        }
        for decl in &member.ident {
            inherited_names.insert(decl.name().to_string());
        }
    }
    for member in &def.member {
        if crate::hir::is_skipped(&member.annotations) {
            continue;
        }
        for decl in &member.ident {
            let name = decl.name();
            if inherited_names.contains(name) {
                push_error(
                    bag,
                    &format!("{key}::{name}"),
                    format!(
                        "struct '{key}' field '{name}' duplicates a field declared by an ancestor"
                    ),
                );
            }
        }
    }
}

/// Copies a base member with its effective wire name pinned as `@rename`.
fn wire_named_members(member: &Member, container: &[Annotation]) -> Vec<Member> {
    member
        .ident
        .iter()
        .map(|decl| {
            let raw = decl.name();
            let wire = effective_wire_name(raw, &member.annotations, container);
            let mut annotations = member.annotations.clone();
            if field_rename(&annotations).is_none() {
                annotations.push(Annotation::Rename { name: wire });
            }
            Member {
                annotations,
                constraints: member.constraints.clone(),
                ty: member.ty.clone(),
                ident: vec![decl.clone()],
                default: member.default.clone(),
                field_id: member.field_id,
                recursive: member.recursive,
                references_deprecated: member.references_deprecated,
            }
        })
        .collect()
}

pub(super) fn apply(
    defs: &mut [Definition],
    scope: &[String],
    inherited: &BTreeMap<String, Vec<Member>>,
) {
    for def in defs {
        match def {
            Definition::ModuleDcl(module) => {
                let mut nested = scope.to_vec();
                nested.push(module.ident.clone());
                apply(&mut module.definition, &nested, inherited);
            }
            Definition::ConstrTypeDcl(constr) => apply_constr(constr, scope, inherited),
            Definition::TypeDcl(TypeDcl::ConstrTypeDcl(constr)) => {
                apply_constr(constr, scope, inherited)
            }
            Definition::TypeDcl(TypeDcl::TypedefDcl(alias)) => {
                if let crate::hir::TypedefType::ConstrTypeDcl(constr) = &mut alias.ty {
                    apply_constr(constr, scope, inherited);
                }
            }
            Definition::InterfaceDcl(interface) => {
                let crate::hir::InterfaceDclInner::InterfaceDef(def) = &mut interface.decl else {
                    continue;
                };
                let mut nested = scope.to_vec();
                nested.push(def.header.ident.clone());
                let Some(body) = &mut def.interface_body else {
                    continue;
                };
                for export in &mut body.0 {
                    if let crate::hir::Export::TypeDcl(type_dcl) = export {
                        match type_dcl {
                            TypeDcl::ConstrTypeDcl(constr) => {
                                apply_constr(constr, &nested, inherited)
                            }
                            TypeDcl::TypedefDcl(alias) => {
                                if let crate::hir::TypedefType::ConstrTypeDcl(constr) =
                                    &mut alias.ty
                                {
                                    apply_constr(constr, &nested, inherited);
                                }
                            }
                            TypeDcl::NativeDcl(_) => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn apply_constr(
    constr: &mut ConstrTypeDcl,
    scope: &[String],
    inherited: &BTreeMap<String, Vec<Member>>,
) {
    match constr {
        ConstrTypeDcl::StructDcl(def) => {
            def.inherited = inherited
                .get(&canonical(scope, &def.ident))
                .cloned()
                .unwrap_or_default();
        }
        ConstrTypeDcl::UnionDef(def) => {
            let mut nested = scope.to_vec();
            nested.push(def.ident.clone());
            for case in &mut def.case {
                if let ElementSpecTy::ConstrTypeDcl(ty) = &mut case.element.ty {
                    apply_constr(ty, &nested, inherited);
                }
            }
        }
        _ => {}
    }
}

fn resolve(
    scope: &[String],
    name: &ScopedName,
    structs: &BTreeMap<String, &StructDcl>,
) -> Option<String> {
    name.resolve_in_scope(scope, |candidate| {
        let key = candidate.join("::");
        structs.contains_key(&key).then_some(key)
    })
}

fn canonical(scope: &[String], ident: &str) -> String {
    scope
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(ident))
        .collect::<Vec<_>>()
        .join("::")
}

fn scope_of(canonical: &str) -> Vec<String> {
    let mut parts = canonical
        .split("::")
        .map(str::to_string)
        .collect::<Vec<_>>();
    parts.pop();
    parts
}

fn push_error(bag: &mut DiagnosticBag, location: &str, message: String) {
    bag.push(
        Diagnostic::error(
            DiagnosticCode::SemanticError,
            0..0,
            format!("struct inheritance: {message}"),
        )
        .with_location(location.to_string()),
    );
}
