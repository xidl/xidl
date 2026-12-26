//! Transient lexical type index used while building the MCP schema catalog.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use xidl_parser::hir;

use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::declarator_name;
use crate::generate::utils::scope::resolve_canonical;

use super::super::schema::SchemaMeta;
use super::super::units::DocumentUnits;
use super::{FlattenTarget, TypeLookup};

struct ScopedStruct<'a> {
    scope: Vec<String>,
    def: &'a hir::StructDcl,
}

struct ScopedTypedef<'a> {
    scope: Vec<String>,
    ty: &'a hir::TypedefType,
    decl: &'a hir::Declarator,
}

/// Borrowed index of every local declaration, struct, typedef, and module scope.
pub(super) struct TypeIndex<'a> {
    local_names: BTreeSet<String>,
    structs: BTreeMap<String, ScopedStruct<'a>>,
    typedefs: BTreeMap<String, ScopedTypedef<'a>>,
    module_annotations: BTreeMap<Vec<String>, Vec<hir::Annotation>>,
    units: &'a DocumentUnits,
}

impl<'a> TypeIndex<'a> {
    /// Scans `spec` once to index all local type declarations and module scopes.
    pub(super) fn collect(spec: &'a hir::Specification, units: &'a DocumentUnits) -> Self {
        let mut index = Self {
            local_names: BTreeSet::new(),
            structs: BTreeMap::new(),
            typedefs: BTreeMap::new(),
            module_annotations: BTreeMap::new(),
            units,
        };
        index.collect_defs(&spec.0, &[]);
        index
    }

    /// Consumes this index, yielding owned local names and module annotations.
    pub(super) fn into_parts(
        self,
    ) -> (
        BTreeSet<String>,
        BTreeMap<Vec<String>, Vec<hir::Annotation>>,
    ) {
        (self.local_names, self.module_annotations)
    }

    fn collect_defs(&mut self, defs: &'a [hir::Definition], scope: &[String]) {
        for def in defs {
            match def {
                hir::Definition::ModuleDcl(module) => {
                    let mut nested = scope.to_vec();
                    nested.push(module.ident.clone());
                    self.module_annotations
                        .entry(nested.clone())
                        .or_default()
                        .extend(module.annotations.iter().cloned());
                    self.collect_defs(&module.definition, &nested);
                }
                hir::Definition::TypeDcl(type_dcl) => self.collect_type_dcl(type_dcl, scope),
                hir::Definition::ConstrTypeDcl(constr) => self.collect_constr(constr, scope),
                hir::Definition::ExceptDcl(except) => {
                    self.local_names
                        .insert(Self::canonical_key(scope, &except.ident));
                }
                hir::Definition::InterfaceDcl(interface) => {
                    self.collect_interface_types(interface, scope);
                }
                _ => {}
            }
        }
    }

    fn collect_interface_types(&mut self, interface: &'a hir::InterfaceDcl, scope: &[String]) {
        let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
            return;
        };
        let Some(body) = &def.interface_body else {
            return;
        };
        let mut nested = scope.to_vec();
        nested.push(def.header.ident.clone());
        for export in &body.0 {
            match export {
                hir::Export::TypeDcl(type_dcl) => self.collect_type_dcl(type_dcl, &nested),
                hir::Export::ExceptDcl(except) => {
                    self.local_names
                        .insert(Self::canonical_key(&nested, &except.ident));
                }
                _ => {}
            }
        }
    }

    fn collect_type_dcl(&mut self, type_dcl: &'a hir::TypeDcl, scope: &[String]) {
        match type_dcl {
            hir::TypeDcl::TypedefDcl(typedef) => {
                if let hir::TypedefType::ConstrTypeDcl(constr) = &typedef.ty {
                    self.collect_constr(constr, scope);
                }
                for decl in &typedef.decl {
                    let key = Self::canonical_key(scope, declarator_name(decl));
                    self.local_names.insert(key.clone());
                    self.typedefs.insert(
                        key,
                        ScopedTypedef {
                            scope: scope.to_vec(),
                            ty: &typedef.ty,
                            decl,
                        },
                    );
                }
            }
            hir::TypeDcl::ConstrTypeDcl(constr) => self.collect_constr(constr, scope),
            hir::TypeDcl::NativeDcl(native) => {
                self.local_names
                    .insert(Self::canonical_key(scope, &native.decl.0));
            }
        }
    }

    fn collect_constr(&mut self, constr: &'a hir::ConstrTypeDcl, scope: &[String]) {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                let key = Self::canonical_key(scope, &def.ident);
                self.local_names.insert(key.clone());
                self.structs.insert(
                    key,
                    ScopedStruct {
                        scope: scope.to_vec(),
                        def,
                    },
                );
            }
            hir::ConstrTypeDcl::EnumDcl(def) => {
                self.local_names
                    .insert(Self::canonical_key(scope, &def.ident));
            }
            hir::ConstrTypeDcl::UnionDef(def) => {
                self.local_names
                    .insert(Self::canonical_key(scope, &def.ident));
            }
            hir::ConstrTypeDcl::BitsetDcl(def) => {
                self.local_names
                    .insert(Self::canonical_key(scope, &def.ident));
            }
            hir::ConstrTypeDcl::BitmaskDcl(def) => {
                self.local_names
                    .insert(Self::canonical_key(scope, &def.ident));
            }
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {}
        }
    }

    fn canonical_key(scope: &[String], ident: &str) -> String {
        if scope.is_empty() {
            ident.to_string()
        } else {
            format!("{}::{ident}", scope.join("::"))
        }
    }

    fn resolve_local(&self, scope: &[String], name: &hir::ScopedName) -> Option<String> {
        resolve_canonical(scope, name, |candidate| {
            self.local_names.contains(candidate)
        })
    }

    fn resolve_flatten_chain(
        &self,
        scope: &[String],
        name: &hir::ScopedName,
        seen: &mut BTreeSet<String>,
    ) -> IdlcResult<FlattenTarget<'_>> {
        if let Some(ext) = self.units.external_ref_for_scoped(name) {
            return Ok(FlattenTarget::Ref(json!({ "$ref": ext })));
        }
        let Some(canonical) = self.resolve_local(scope, name) else {
            return Err(Self::unresolved_error(scope, name));
        };
        if !seen.insert(canonical.clone()) {
            return Ok(FlattenTarget::Ref(SchemaMeta::local_ref(
                &canonical.replace("::", "."),
            )));
        }
        if let Some(entry) = self.structs.get(&canonical) {
            return Ok(FlattenTarget::Struct {
                canonical,
                scope: &entry.scope,
                def: entry.def,
            });
        }
        if let Some(alias) = self.typedefs.get(&canonical)
            && matches!(alias.decl, hir::Declarator::SimpleDeclarator(_))
        {
            match alias.ty {
                hir::TypedefType::TypeSpec(hir::TypeSpec::MapType(map)) => {
                    return Ok(FlattenTarget::Map {
                        scope: &alias.scope,
                        map,
                    });
                }
                hir::TypedefType::TypeSpec(hir::TypeSpec::ScopedName(next)) => {
                    return self.resolve_flatten_chain(&alias.scope, next, seen);
                }
                hir::TypedefType::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(def)) => {
                    return Ok(FlattenTarget::Struct {
                        canonical,
                        scope: &alias.scope,
                        def,
                    });
                }
                _ => {}
            }
        }
        Ok(FlattenTarget::Ref(SchemaMeta::local_ref(
            &canonical.replace("::", "."),
        )))
    }

    fn unresolved_error(scope: &[String], name: &hir::ScopedName) -> IdlcError {
        IdlcError::rpc(format!(
            "MCP schema: type '{}' does not resolve in scope '{}'",
            name.name.join("::"),
            scope.join("::")
        ))
    }
}

impl TypeLookup for TypeIndex<'_> {
    fn resolve_ref(&self, scope: &[String], name: &hir::ScopedName) -> IdlcResult<Value> {
        if let Some(ext) = self.units.external_ref_for_scoped(name) {
            return Ok(json!({ "$ref": ext }));
        }
        let canonical = self
            .resolve_local(scope, name)
            .ok_or_else(|| Self::unresolved_error(scope, name))?;
        Ok(SchemaMeta::local_ref(&canonical.replace("::", ".")))
    }

    fn resolve_flatten(
        &self,
        scope: &[String],
        name: &hir::ScopedName,
    ) -> IdlcResult<FlattenTarget<'_>> {
        let mut seen = BTreeSet::new();
        self.resolve_flatten_chain(scope, name, &mut seen)
    }
}
