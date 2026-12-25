//! Rust-target analysis of references to `@deprecated` declarations.

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use xidl_parser::hir;

/// Index of `@deprecated` declarations in a specification for Rust lint suppression.
#[derive(Debug, Default, Clone)]
pub(crate) struct DeprecatedReferences {
    deprecated: HashSet<Vec<String>>,
}

impl DeprecatedReferences {
    /// Collects all `@deprecated` declaration paths declared in `spec`.
    pub(crate) fn collect(spec: &hir::Specification) -> Self {
        let mut index = Self::default();
        index.collect_definitions(&spec.0, &[]);
        index
    }

    /// Reports whether any scoped name inside `ty` resolves to a deprecated declaration.
    pub(crate) fn type_references_deprecated(&self, scope: &[String], ty: &hir::TypeSpec) -> bool {
        match ty {
            hir::TypeSpec::ScopedName(name) => self.resolve(scope, name),
            hir::TypeSpec::SequenceType(sequence) => {
                self.type_references_deprecated(scope, &sequence.ty)
            }
            hir::TypeSpec::MapType(map) => {
                self.type_references_deprecated(scope, &map.key)
                    || self.type_references_deprecated(scope, &map.value)
            }
            hir::TypeSpec::TemplateType(template) => template
                .args
                .iter()
                .any(|arg| self.type_references_deprecated(scope, arg)),
            _ => false,
        }
    }

    /// Reports whether `def` has a parent or member referencing a deprecated declaration.
    pub(crate) fn struct_references_deprecated(
        &self,
        scope: &[String],
        def: &hir::StructDcl,
    ) -> bool {
        def.parent
            .first()
            .is_some_and(|parent| self.resolve(scope, parent))
            || def
                .member
                .iter()
                .any(|member| self.type_references_deprecated(scope, &member.ty))
    }

    /// Reports whether any case payload of `def` references a deprecated declaration.
    pub(crate) fn union_references_deprecated(
        &self,
        scope: &[String],
        def: &hir::UnionDef,
    ) -> bool {
        def.case.iter().any(|case| match &case.element.ty {
            hir::ElementSpecTy::TypeSpec(ty) => self.type_references_deprecated(scope, ty),
            hir::ElementSpecTy::ConstrTypeDcl(_) => false,
        })
    }

    /// Reports whether any member of `def` references a deprecated declaration.
    pub(crate) fn exception_references_deprecated(
        &self,
        scope: &[String],
        def: &hir::ExceptDcl,
    ) -> bool {
        def.member
            .iter()
            .any(|member| self.type_references_deprecated(scope, &member.ty))
    }

    /// Reports whether `def` aliases a type referencing a deprecated declaration.
    pub(crate) fn typedef_references_deprecated(
        &self,
        scope: &[String],
        def: &hir::TypedefDcl,
    ) -> bool {
        match &def.ty {
            hir::TypedefType::TypeSpec(ty) => self.type_references_deprecated(scope, ty),
            hir::TypedefType::ConstrTypeDcl(_) => false,
        }
    }

    fn collect_definitions(&mut self, definitions: &[hir::Definition], scope: &[String]) {
        for definition in definitions {
            match definition {
                hir::Definition::ModuleDcl(module) => {
                    let mut nested = scope.to_vec();
                    nested.push(module.ident.clone());
                    self.collect_definitions(&module.definition, &nested);
                }
                hir::Definition::ConstrTypeDcl(constr)
                | hir::Definition::TypeDcl(hir::TypeDcl::ConstrTypeDcl(constr)) => {
                    self.collect_constr(constr, scope);
                }
                hir::Definition::TypeDcl(hir::TypeDcl::TypedefDcl(alias)) => {
                    if Self::has_deprecated(&alias.annotations) {
                        for decl in &alias.decl {
                            let mut path = scope.to_vec();
                            path.push(decl.name().to_string());
                            self.deprecated.insert(path);
                        }
                    }
                    if let hir::TypedefType::ConstrTypeDcl(constr) = &alias.ty {
                        self.collect_constr(constr, scope);
                    }
                }
                hir::Definition::ExceptDcl(except) if Self::has_deprecated(&except.annotations) => {
                    let mut path = scope.to_vec();
                    path.push(except.ident.clone());
                    self.deprecated.insert(path);
                }
                _ => {}
            }
        }
    }

    fn collect_constr(&mut self, constr: &hir::ConstrTypeDcl, scope: &[String]) {
        let (ident, annotations) = Self::constr_header(constr);
        if Self::has_deprecated(annotations) {
            let mut path = scope.to_vec();
            path.push(ident.to_string());
            self.deprecated.insert(path);
        }
    }

    fn resolve(&self, scope: &[String], name: &hir::ScopedName) -> bool {
        if !name.is_root {
            let super_count = name
                .name
                .iter()
                .take_while(|segment| segment.as_str() == "super")
                .count();
            if super_count > 0 {
                let Some(base_len) = scope.len().checked_sub(super_count) else {
                    return false;
                };
                let mut candidate = scope[..base_len].to_vec();
                candidate.extend_from_slice(&name.name[super_count..]);
                return self.deprecated.contains(&candidate);
            }
        }
        let depth = if name.is_root { 0 } else { scope.len() };
        for depth in (0..=depth).rev() {
            let mut candidate = scope[..depth].to_vec();
            candidate.extend_from_slice(&name.name);
            if self.deprecated.contains(&candidate) {
                return true;
            }
        }
        false
    }

    fn constr_header(constr: &hir::ConstrTypeDcl) -> (&str, &[hir::Annotation]) {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::EnumDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::UnionDef(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::BitsetDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::BitmaskDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::StructForwardDcl(def) => (&def.ident, &def.annotations),
            hir::ConstrTypeDcl::UnionForwardDcl(def) => (&def.ident, &def.annotations),
        }
    }

    fn has_deprecated(annotations: &[hir::Annotation]) -> bool {
        annotations.iter().any(|annotation| {
            hir::annotation_name(annotation)
                .is_some_and(|name| name.eq_ignore_ascii_case("deprecated"))
        })
    }
}
