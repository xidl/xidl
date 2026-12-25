//! Module-level `@deprecated` inheritance for the declarations inside it.

use crate::hir::{Annotation, ConstrTypeDcl, Definition, Specification, TypeDcl, annotation_name};
use std::collections::BTreeMap;

impl Specification {
    /// Appends the innermost enclosing module's `@deprecated` to every
    /// declaration that lacks its own, so a target inherits module
    /// deprecation without re-walking module scopes. The most specific
    /// annotation already on a declaration wins.
    pub(crate) fn inherit_module_deprecation(&mut self) {
        // A module may arrive split across several blocks; targets merge
        // them into one declaration, so a block's annotation governs every
        // block at the same module path.
        let mut deprecated_modules = BTreeMap::new();
        collect_module_deprecation(&self.0, &[], &mut deprecated_modules);
        ModuleDeprecation {
            deprecated_modules: &deprecated_modules,
        }
        .apply(&mut self.0, &[], None);
    }
}

/// The `@deprecated` of each deprecated module path; the first block wins
/// when a path carries more than one.
type ModuleDeprecations = BTreeMap<Vec<String>, Annotation>;

fn collect_module_deprecation(
    definitions: &[Definition],
    path: &[String],
    out: &mut ModuleDeprecations,
) {
    for definition in definitions {
        if let Definition::ModuleDcl(module) = definition {
            let mut nested = path.to_vec();
            nested.push(module.ident.clone());
            if let Some(annotation) = deprecated(&module.annotations) {
                out.entry(nested.clone())
                    .or_insert_with(|| annotation.clone());
            }
            collect_module_deprecation(&module.definition, &nested, out);
        }
    }
}

struct ModuleDeprecation<'a> {
    deprecated_modules: &'a ModuleDeprecations,
}

impl ModuleDeprecation<'_> {
    /// `governing` is the deprecation already ruling the declarations of
    /// this level: the enclosing module's own annotation, or its nearest
    /// deprecated ancestor's.
    fn apply(
        &self,
        definitions: &mut [Definition],
        path: &[String],
        governing: Option<&Annotation>,
    ) {
        for definition in definitions {
            match definition {
                Definition::ModuleDcl(module) => {
                    let mut nested = path.to_vec();
                    nested.push(module.ident.clone());
                    let own = self.deprecated_modules.get(&nested).or(governing);
                    self.apply(&mut module.definition, &nested, own);
                }
                other => other.inherit_deprecation(governing),
            }
        }
    }
}

impl Definition {
    fn inherit_deprecation(&mut self, inherited: Option<&Annotation>) {
        let Some(inherited) = inherited else {
            return;
        };
        match self {
            Definition::ConstrTypeDcl(constr) => constr.inherit_deprecation(inherited),
            Definition::TypeDcl(TypeDcl::ConstrTypeDcl(constr)) => {
                constr.inherit_deprecation(inherited)
            }
            Definition::TypeDcl(TypeDcl::TypedefDcl(alias)) => {
                push_inherited(&mut alias.annotations, inherited)
            }
            Definition::ExceptDcl(except) => push_inherited(&mut except.annotations, inherited),
            Definition::InterfaceDcl(interface) => {
                push_inherited(&mut interface.annotations, inherited)
            }
            _ => {}
        }
    }
}

impl ConstrTypeDcl {
    fn inherit_deprecation(&mut self, inherited: &Annotation) {
        let annotations = match self {
            ConstrTypeDcl::StructDcl(def) => &mut def.annotations,
            ConstrTypeDcl::EnumDcl(def) => &mut def.annotations,
            ConstrTypeDcl::UnionDef(def) => &mut def.annotations,
            ConstrTypeDcl::BitsetDcl(def) => &mut def.annotations,
            ConstrTypeDcl::BitmaskDcl(def) => &mut def.annotations,
            _ => return,
        };
        push_inherited(annotations, inherited);
    }
}

/// The first `@deprecated` annotation in the list, if any.
fn deprecated(annotations: &[Annotation]) -> Option<&Annotation> {
    annotations
        .iter()
        .find(|annotation| is_deprecated(annotation))
}

fn is_deprecated(annotation: &Annotation) -> bool {
    annotation_name(annotation)
        .map(|name| name.eq_ignore_ascii_case("deprecated"))
        .unwrap_or(false)
}

fn push_inherited(annotations: &mut Vec<Annotation>, inherited: &Annotation) {
    if deprecated(annotations).is_none() {
        annotations.push(inherited.clone());
    }
}
