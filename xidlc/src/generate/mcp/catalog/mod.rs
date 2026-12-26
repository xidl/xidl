//! Lexical type index and named JSON Schema catalog for an MCP document.

mod index;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use xidl_parser::hir;

use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::scope::resolve_canonical;
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name};

use super::schema::{SchemaBuilder, SchemaMeta};
use super::units::DocumentUnits;
use index::TypeIndex;

/// Resolved target of a `@flatten` or inherited struct reference.
pub(super) enum FlattenTarget<'a> {
    /// Local struct definition to inline directly into the enclosing object.
    Struct {
        canonical: String,
        scope: &'a [String],
        def: &'a hir::StructDcl,
    },
    /// Local map typedef contributing `additionalProperties`.
    Map {
        scope: &'a [String],
        map: &'a hir::MapType,
    },
    /// External or non-struct reference composed via `allOf`.
    Ref(Value),
}

/// Type lookup contract implemented by the transient build index and final catalog.
pub(super) trait TypeLookup {
    /// Resolves `name` in `scope` into a local or external `$ref` schema object.
    fn resolve_ref(&self, scope: &[String], name: &hir::ScopedName) -> IdlcResult<Value>;

    /// Resolves a `@flatten` or parent struct reference in `scope`.
    fn resolve_flatten(
        &self,
        scope: &[String],
        name: &hir::ScopedName,
    ) -> IdlcResult<FlattenTarget<'_>>;
}

/// Completed catalog of all named JSON Schemas declared in one IDL document.
pub(super) struct SchemaCatalog {
    local_names: BTreeSet<String>,
    schemas: BTreeMap<String, Value>,
    module_annotations: BTreeMap<Vec<String>, Vec<hir::Annotation>>,
    units: DocumentUnits,
}

impl SchemaCatalog {
    /// Builds the complete named schema catalog for `spec`.
    pub(super) fn build(spec: &hir::Specification, units: &DocumentUnits) -> IdlcResult<Self> {
        let index = TypeIndex::collect(spec, units);
        let mut schemas = BTreeMap::new();
        Self::render_defs(&index, &spec.0, &[], &mut schemas)?;
        let (local_names, module_annotations) = index.into_parts();
        Ok(Self {
            local_names,
            schemas,
            module_annotations,
            units: units.clone(),
        })
    }

    /// Returns all named schemas keyed by dotted canonical name.
    pub(super) fn schemas(&self) -> &BTreeMap<String, Value> {
        &self.schemas
    }

    /// Renders a type reference in `scope` against this catalog.
    pub(super) fn schema_for_type(
        &self,
        scope: &[String],
        ty: &hir::TypeSpec,
    ) -> IdlcResult<Value> {
        SchemaBuilder::new(self, scope).type_schema(ty)
    }

    /// Returns enclosing module annotation slices from innermost module outward.
    pub(super) fn enclosing_annotations(&self, module_path: &[String]) -> Vec<&[hir::Annotation]> {
        let mut out = Vec::new();
        for len in (1..=module_path.len()).rev() {
            if let Some(annotations) = self.module_annotations.get(&module_path[..len]) {
                out.push(annotations.as_slice());
            }
        }
        out
    }

    fn render_defs(
        index: &TypeIndex<'_>,
        defs: &[hir::Definition],
        scope: &[String],
        out: &mut BTreeMap<String, Value>,
    ) -> IdlcResult<()> {
        for def in defs {
            match def {
                hir::Definition::ModuleDcl(module) => {
                    let mut nested = scope.to_vec();
                    nested.push(module.ident.clone());
                    Self::render_defs(index, &module.definition, &nested, out)?;
                }
                hir::Definition::TypeDcl(type_dcl) => {
                    Self::render_type_dcl(index, type_dcl, scope, out)?;
                }
                hir::Definition::ConstrTypeDcl(constr) => {
                    Self::render_constr(index, constr, scope, out)?;
                }
                hir::Definition::ExceptDcl(except) => {
                    let schema = SchemaBuilder::new(index, scope).exception_schema(except)?;
                    out.insert(scoped_name(scope, &except.ident), schema);
                }
                hir::Definition::InterfaceDcl(interface) => {
                    Self::render_interface_types(index, interface, scope, out)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn render_interface_types(
        index: &TypeIndex<'_>,
        interface: &hir::InterfaceDcl,
        scope: &[String],
        out: &mut BTreeMap<String, Value>,
    ) -> IdlcResult<()> {
        let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
            return Ok(());
        };
        let Some(body) = &def.interface_body else {
            return Ok(());
        };
        let mut nested = scope.to_vec();
        nested.push(def.header.ident.clone());
        for export in &body.0 {
            match export {
                hir::Export::TypeDcl(type_dcl) => {
                    Self::render_type_dcl(index, type_dcl, &nested, out)?;
                }
                hir::Export::ExceptDcl(except) => {
                    let schema = SchemaBuilder::new(index, &nested).exception_schema(except)?;
                    out.insert(scoped_name(&nested, &except.ident), schema);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn render_type_dcl(
        index: &TypeIndex<'_>,
        type_dcl: &hir::TypeDcl,
        scope: &[String],
        out: &mut BTreeMap<String, Value>,
    ) -> IdlcResult<()> {
        let builder = SchemaBuilder::new(index, scope);
        match type_dcl {
            hir::TypeDcl::TypedefDcl(typedef) => {
                let constr_name = match &typedef.ty {
                    hir::TypedefType::ConstrTypeDcl(constr) => {
                        Self::render_constr(index, constr, scope, out)?;
                        Self::constr_ident(constr).map(|ident| scoped_name(scope, ident))
                    }
                    hir::TypedefType::TypeSpec(_) => None,
                };
                for decl in &typedef.decl {
                    let name = scoped_name(scope, declarator_name(decl));
                    if constr_name.as_deref() == Some(name.as_str()) {
                        if matches!(decl, hir::Declarator::ArrayDeclarator(_))
                            && let Some(base) = out.get(&name).cloned()
                        {
                            out.insert(name, SchemaMeta::apply_declarator(base, decl));
                        }
                        continue;
                    }
                    let schema = match &typedef.ty {
                        hir::TypedefType::TypeSpec(ty) => builder.decl_schema(ty, decl)?,
                        hir::TypedefType::ConstrTypeDcl(_) => {
                            let target = constr_name
                                .as_deref()
                                .map(SchemaMeta::local_ref)
                                .unwrap_or_else(|| json!({}));
                            SchemaMeta::apply_declarator(target, decl)
                        }
                    };
                    out.insert(name, schema);
                }
            }
            hir::TypeDcl::ConstrTypeDcl(constr) => {
                Self::render_constr(index, constr, scope, out)?;
            }
            hir::TypeDcl::NativeDcl(native) => {
                out.insert(scoped_name(scope, &native.decl.0), json!({}));
            }
        }
        Ok(())
    }

    fn render_constr(
        index: &TypeIndex<'_>,
        constr: &hir::ConstrTypeDcl,
        scope: &[String],
        out: &mut BTreeMap<String, Value>,
    ) -> IdlcResult<()> {
        let builder = SchemaBuilder::new(index, scope);
        let (ident, schema) = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => (&def.ident, builder.struct_schema(def)?),
            hir::ConstrTypeDcl::EnumDcl(def) => (&def.ident, builder.enum_schema(def)?),
            hir::ConstrTypeDcl::UnionDef(def) => (&def.ident, builder.union_schema(def)?),
            hir::ConstrTypeDcl::BitmaskDcl(def) => (&def.ident, builder.bitmask_schema(def)?),
            hir::ConstrTypeDcl::BitsetDcl(def) => (&def.ident, builder.bitset_schema(def)?),
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                return Ok(());
            }
        };
        out.insert(scoped_name(scope, ident), schema);
        Ok(())
    }

    fn constr_ident(constr: &hir::ConstrTypeDcl) -> Option<&str> {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => Some(&def.ident),
            hir::ConstrTypeDcl::EnumDcl(def) => Some(&def.ident),
            hir::ConstrTypeDcl::UnionDef(def) => Some(&def.ident),
            hir::ConstrTypeDcl::BitmaskDcl(def) => Some(&def.ident),
            hir::ConstrTypeDcl::BitsetDcl(def) => Some(&def.ident),
            hir::ConstrTypeDcl::StructForwardDcl(def) => Some(&def.ident),
            hir::ConstrTypeDcl::UnionForwardDcl(def) => Some(&def.ident),
        }
    }
}

impl TypeLookup for SchemaCatalog {
    fn resolve_ref(&self, scope: &[String], name: &hir::ScopedName) -> IdlcResult<Value> {
        if let Some(ext) = self.units.external_ref_for_scoped(name) {
            return Ok(json!({ "$ref": ext }));
        }
        let canonical = resolve_canonical(scope, name, |candidate| {
            self.local_names.contains(candidate)
        })
        .ok_or_else(|| {
            IdlcError::rpc(format!(
                "MCP schema: type '{}' does not resolve in scope '{}'",
                name.name.join("::"),
                scope.join("::")
            ))
        })?;
        Ok(SchemaMeta::local_ref(&canonical.replace("::", ".")))
    }

    fn resolve_flatten(
        &self,
        scope: &[String],
        name: &hir::ScopedName,
    ) -> IdlcResult<FlattenTarget<'_>> {
        Ok(FlattenTarget::Ref(self.resolve_ref(scope, name)?))
    }
}
