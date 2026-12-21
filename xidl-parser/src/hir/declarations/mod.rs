//! Canonical declaration paths shared by semantic analysis and version projection.

use super::ScopedName;
use crate::hir::{ConstrTypeDcl, Definition, Export, InterfaceDclInner, TypeDcl, TypedefType};
use std::collections::BTreeSet;

/// Names declared in one specification, resolved with IDL lexical scope.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DeclarationNames(BTreeSet<String>);

/// The role of a named declaration within its lexical scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeclarationKind {
    /// A module or interface that introduces a namespace.
    Scope,
    /// A named type, including an exception or a typedef.
    Type,
    /// A named constant value.
    Constant,
    /// An enum or bitmask member owned by its enclosing type.
    Member,
}

#[derive(Clone, Copy)]
pub(crate) enum Declaration<'a> {
    Constructed(&'a ConstrTypeDcl),
    Alias(&'a TypedefType, &'a super::Declarator),
    Other(DeclarationKind),
}

impl DeclarationNames {
    /// Collects all declarations, including names exported by interfaces.
    pub fn collect(definitions: &[Definition]) -> Self {
        let mut names = Self::default();
        Self::visit(definitions, "", &mut |name| {
            names.0.insert(name.to_string());
        });
        names
    }

    /// Checks whether a canonical path names a declaration.
    pub fn contains(&self, name: &str) -> bool {
        self.0.contains(name)
    }

    /// Resolves a known reference without rebinding it in a consumer's scope.
    pub fn resolve(&self, scope: &[String], name: &ScopedName) -> Option<ScopedName> {
        name.resolve_in_scope(scope, |candidate| {
            if self.0.contains(&candidate.join("::")) {
                Some(ScopedName {
                    is_root: true,
                    name: candidate.to_vec(),
                })
            } else {
                None
            }
        })
    }

    /// Visits the path of every named declaration in source order.
    pub(crate) fn visit(definitions: &[Definition], path: &str, visit: &mut impl FnMut(&str)) {
        Self::visit_declarations(definitions, path, &mut |name, _| visit(name));
    }

    /// Visits canonical paths and declaration roles in source order.
    pub fn visit_declarations(
        definitions: &[Definition],
        path: &str,
        visit: &mut impl FnMut(&str, DeclarationKind),
    ) {
        Self::walk(definitions, path, &mut |name, declaration| {
            let kind = match declaration {
                Declaration::Other(kind) => kind,
                Declaration::Constructed(_) | Declaration::Alias(..) => DeclarationKind::Type,
            };
            visit(name, kind);
        });
    }

    pub(crate) fn walk<'a>(
        definitions: &'a [Definition],
        path: &str,
        visit: &mut impl FnMut(&str, Declaration<'a>),
    ) {
        for definition in definitions {
            match definition {
                Definition::Pragma(_) | Definition::AnnotationDcl(_) => {}
                Definition::ModuleDcl(module) => {
                    let here = Self::join(path, &module.ident);
                    visit(&here, Declaration::Other(DeclarationKind::Scope));
                    Self::walk(&module.definition, &here, visit);
                }
                Definition::TypeDcl(type_dcl) => Self::type_dcl(type_dcl, path, visit),
                Definition::ConstrTypeDcl(constr) => Self::constr(constr, path, visit),
                Definition::ConstDcl(const_dcl) => visit(
                    &Self::join(path, &const_dcl.ident),
                    Declaration::Other(DeclarationKind::Constant),
                ),
                Definition::ExceptDcl(except) => visit(
                    &Self::join(path, &except.ident),
                    Declaration::Other(DeclarationKind::Type),
                ),
                Definition::InterfaceDcl(interface) => {
                    let ident = match &interface.decl {
                        InterfaceDclInner::InterfaceForwardDcl(forward) => forward.ident.clone(),
                        InterfaceDclInner::InterfaceDef(def) => def.header.ident.clone(),
                    };
                    let here = Self::join(path, &ident);
                    visit(&here, Declaration::Other(DeclarationKind::Scope));
                    let InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
                        continue;
                    };
                    let Some(body) = &def.interface_body else {
                        continue;
                    };
                    for export in &body.0 {
                        match export {
                            Export::TypeDcl(type_dcl) => Self::type_dcl(type_dcl, &here, visit),
                            Export::ExceptDcl(except) => visit(
                                &Self::join(&here, &except.ident),
                                Declaration::Other(DeclarationKind::Type),
                            ),
                            Export::ConstDcl(const_dcl) => visit(
                                &Self::join(&here, &const_dcl.ident),
                                Declaration::Other(DeclarationKind::Constant),
                            ),
                            Export::OpDcl(_) | Export::AttrDcl(_) => {}
                        }
                    }
                }
            }
        }
    }

    fn type_dcl<'a>(
        type_dcl: &'a TypeDcl,
        path: &str,
        visit: &mut impl FnMut(&str, Declaration<'a>),
    ) {
        match type_dcl {
            TypeDcl::ConstrTypeDcl(constr) => Self::constr(constr, path, visit),
            TypeDcl::TypedefDcl(typedef) => {
                if let TypedefType::ConstrTypeDcl(constr) = &typedef.ty {
                    Self::constr(constr, path, visit);
                }
                for declarator in &typedef.decl {
                    visit(
                        &Self::join(path, declarator.name()),
                        Declaration::Alias(&typedef.ty, declarator),
                    );
                }
            }
            TypeDcl::NativeDcl(native) => visit(
                &Self::join(path, &native.decl.0),
                Declaration::Other(DeclarationKind::Type),
            ),
        }
    }

    fn constr<'a>(
        constr: &'a ConstrTypeDcl,
        path: &str,
        visit: &mut impl FnMut(&str, Declaration<'a>),
    ) {
        let (ident, members): (&str, Vec<&str>) = match constr {
            ConstrTypeDcl::StructDcl(value) => (&value.ident, Vec::new()),
            ConstrTypeDcl::StructForwardDcl(value) => (&value.ident, Vec::new()),
            ConstrTypeDcl::EnumDcl(value) => (
                &value.ident,
                value
                    .member
                    .iter()
                    .map(|member| member.ident.as_str())
                    .collect(),
            ),
            ConstrTypeDcl::UnionDef(value) => (&value.ident, Vec::new()),
            ConstrTypeDcl::UnionForwardDcl(value) => (&value.ident, Vec::new()),
            ConstrTypeDcl::BitsetDcl(value) => (&value.ident, Vec::new()),
            ConstrTypeDcl::BitmaskDcl(value) => (
                &value.ident,
                value.value.iter().map(|bit| bit.ident.as_str()).collect(),
            ),
        };
        let here = Self::join(path, ident);
        visit(&here, Declaration::Constructed(constr));
        for member in members {
            visit(
                &Self::join(&here, member),
                Declaration::Other(DeclarationKind::Member),
            );
        }
        if let ConstrTypeDcl::UnionDef(value) = constr {
            for case in &value.case {
                if let super::ElementSpecTy::ConstrTypeDcl(nested) = &case.element.ty {
                    Self::constr(nested, &here, visit);
                }
            }
        }
    }

    fn join(path: &str, ident: &str) -> String {
        if path.is_empty() {
            ident.to_string()
        } else {
            format!("{path}::{ident}")
        }
    }
}

#[cfg(test)]
mod tests;
