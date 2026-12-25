//! Schema declarations shared by document renderers.

use super::schema::{
    apply_deprecation, apply_deprecation_note, apply_schema_description, doc_text,
    schema_deprecation,
};
use super::scope::SchemaScope;
use crate::error::IdlcResult;
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name};
use crate::openapi::RefOr;
use crate::openapi::schema::{ObjectBuilder, Schema, Type};
use std::collections::{BTreeMap, HashSet};
use xidl_parser::hir;
use xidl_parser::rest_hir::HttpException;

/// Schemas keyed by their canonical, module-qualified names.
#[derive(Default)]
pub(super) struct ComponentSchemas {
    pub(super) schemas: BTreeMap<String, RefOr<Schema>>,
}

impl ComponentSchemas {
    /// Collects the schemas introduced by one declaration in its defining scope.
    pub(super) fn collect(
        &mut self,
        def: &hir::Definition,
        scope: SchemaScope<'_>,
        exceptions: &[HttpException],
    ) -> IdlcResult<()> {
        match def {
            hir::Definition::TypeDcl(hir::TypeDcl::TypedefDcl(typedef)) => {
                for decl in &typedef.decl {
                    let name = scoped_name(scope.module_path, declarator_name(decl));
                    let schema = match &typedef.ty {
                        hir::TypedefType::TypeSpec(ty) => scope.schema_for_type(ty)?,
                        hir::TypedefType::ConstrTypeDcl(constr) => {
                            self.collect_constr_type(constr, scope)?;
                            scope.schema_for_constr_type(constr)
                        }
                    };
                    self.schemas
                        .insert(name, SchemaScope::apply_declarator(schema, decl));
                }
            }
            hir::Definition::TypeDcl(hir::TypeDcl::ConstrTypeDcl(constr))
            | hir::Definition::ConstrTypeDcl(constr) => self.collect_constr_type(constr, scope)?,
            hir::Definition::ExceptDcl(except) => {
                self.collect_exception(except, scope, exceptions)?
            }
            _ => {}
        }
        Ok(())
    }

    fn collect_constr_type(
        &mut self,
        constr: &hir::ConstrTypeDcl,
        scope: SchemaScope<'_>,
    ) -> IdlcResult<()> {
        let mut notes = Vec::new();
        let (ident, annotations, schema) = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                let schema = scope.schema_for_fields(&def.member, &def.annotations, &def.parent)?;
                (&def.ident, &def.annotations, schema)
            }
            hir::ConstrTypeDcl::EnumDcl(def) => {
                let mut values = Vec::new();
                for value in &def.member {
                    let wire = hir::effective_wire_name(
                        &value.ident,
                        &value.annotations,
                        &def.annotations,
                    );
                    if let Some(info) = schema_deprecation(&value.annotations)? {
                        notes.push(info.enumerator_note(&wire));
                    }
                    values.push(serde_json::Value::String(wire));
                }
                let schema = RefOr::T(Schema::from(
                    ObjectBuilder::new()
                        .schema_type(Type::String)
                        .enum_values(Some(values)),
                ));
                (&def.ident, &def.annotations, schema)
            }
            hir::ConstrTypeDcl::UnionDef(def) => {
                (&def.ident, &def.annotations, scope.schema_for_union(def)?)
            }
            hir::ConstrTypeDcl::BitsetDcl(hir::BitsetDcl {
                ident, annotations, ..
            })
            | hir::ConstrTypeDcl::BitmaskDcl(hir::BitmaskDcl {
                ident, annotations, ..
            }) => (
                ident,
                annotations,
                ObjectBuilder::new().schema_type(Type::Integer).into(),
            ),
            hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
                return Ok(());
            }
        };
        let name = scoped_name(scope.module_path, ident);
        self.schemas
            .insert(name, Self::documented(schema, annotations, notes)?);
        Ok(())
    }

    fn collect_exception(
        &mut self,
        except: &hir::ExceptDcl,
        scope: SchemaScope<'_>,
        exceptions: &[HttpException],
    ) -> IdlcResult<()> {
        let name = scoped_name(scope.module_path, &except.ident);
        // Projected HTTP exceptions split `@header`/`@cookie` metadata from body fields.
        let projected = exceptions
            .iter()
            .find(|item| item.ident == except.ident && item.module_path == scope.module_path);
        let body_members: Vec<hir::Member> = match projected {
            Some(exception) => {
                let body_fields: HashSet<&str> = exception
                    .body
                    .iter()
                    .map(|field| field.field.as_str())
                    .collect();
                except
                    .member
                    .iter()
                    .filter_map(|member| {
                        let ident = member
                            .ident
                            .iter()
                            .filter(|decl| body_fields.contains(declarator_name(decl)))
                            .cloned()
                            .collect::<Vec<_>>();
                        (!ident.is_empty()).then(|| hir::Member {
                            ident,
                            ..member.clone()
                        })
                    })
                    .collect()
            }
            None => except.member.clone(),
        };
        let schema = scope.schema_for_fields(&body_members, &except.annotations, &[])?;
        self.schemas.insert(
            name,
            Self::documented(schema, &except.annotations, Vec::new())?,
        );
        Ok(())
    }

    /// Appends enumerator deprecations after the declaration's own documentation.
    fn documented(
        schema: RefOr<Schema>,
        annotations: &[hir::Annotation],
        notes: Vec<String>,
    ) -> IdlcResult<RefOr<Schema>> {
        let deprecated = schema_deprecation(annotations)?;
        let mut lines = apply_deprecation_note(doc_text(annotations), deprecated.as_ref())
            .into_iter()
            .collect::<Vec<_>>();
        lines.extend(notes);
        let description = (!lines.is_empty()).then(|| lines.join("\n"));
        let schema = apply_schema_description(schema, description.as_deref());
        Ok(apply_deprecation(schema, deprecated.as_ref()))
    }
}
