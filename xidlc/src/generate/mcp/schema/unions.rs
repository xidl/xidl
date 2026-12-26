//! Union schema rendering for tagged, discriminated, and `@http` IDL unions.

use serde_json::{Map, Value, json};
use xidl_parser::hir;

use crate::error::IdlcResult;
use crate::generate::utils::union_wire::UnionWire;
use crate::generate::utils::{declarator_name, has_annotation};

use super::super::catalog::TypeLookup;
use super::objects::StructBuild;
use super::{SchemaBuilder, SchemaMeta};

impl<L: TypeLookup> SchemaBuilder<'_, L> {
    /// Renders a `hir::UnionDef` into a `oneOf` discriminated or tagged schema.
    pub(in crate::generate::mcp) fn union_schema(&self, def: &hir::UnionDef) -> IdlcResult<Value> {
        let mut schema = if def.case.is_empty() {
            json!({ "type": "object" })
        } else {
            let is_http = has_annotation(&def.annotations, "http");
            let discriminator = def.discriminator();
            let mut variants = Vec::with_capacity(def.case.len());
            for case in &def.case {
                variants.push(self.union_case_schema(case, is_http, discriminator.as_deref())?);
            }
            json!({ "oneOf": variants })
        };
        let deprecated = SchemaMeta::deprecation(&def.annotations)?;
        SchemaMeta::apply_doc_and_deprecation(
            &mut schema,
            SchemaMeta::doc_text(&def.annotations),
            deprecated.as_ref(),
        );
        Ok(schema)
    }

    fn union_case_schema(
        &self,
        case: &hir::Case,
        is_http: bool,
        discriminator: Option<&str>,
    ) -> IdlcResult<Value> {
        if is_http {
            let name = declarator_name(&case.element.value).to_string();
            let payload = self.element_schema(&case.element)?;
            let mut props = Map::new();
            props.insert(name.clone(), payload);
            return Ok(json!({
                "type": "object",
                "properties": props,
                "required": [name],
                "additionalProperties": false,
            }));
        }

        let tags: Vec<Value> = UnionWire::tags(case)
            .into_iter()
            .map(Value::String)
            .collect();
        let tag_schema = json!({ "type": "string", "enum": tags });

        if let Some(disc_field) = discriminator {
            return self.discriminated_case_schema(case, disc_field, tag_schema);
        }

        let payload = self.element_schema(&case.element)?;
        Ok(json!({
            "type": "object",
            "properties": {
                "tag": tag_schema,
                "data": payload,
            },
            "required": ["tag", "data"],
            "additionalProperties": false,
        }))
    }

    fn discriminated_case_schema(
        &self,
        case: &hir::Case,
        disc_field: &str,
        tag_schema: Value,
    ) -> IdlcResult<Value> {
        let mut build = StructBuild::new(declarator_name(&case.element.value));
        build
            .acc
            .push_property(disc_field.to_string(), tag_schema, true);

        match &case.element.ty {
            hir::ElementSpecTy::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(def)) => {
                self.collect_struct_fields(def, &mut build)?;
            }
            hir::ElementSpecTy::TypeSpec(hir::TypeSpec::ScopedName(name)) => {
                self.include_flattened_name(name, &mut build)?;
            }
            _ => {
                let payload = self.element_schema(&case.element)?;
                build.acc.all_of.push(payload);
            }
        }
        let mut branch = build.finish();
        let deprecated = SchemaMeta::deprecation(&case.element.annotations)?;
        SchemaMeta::apply_doc_and_deprecation(
            &mut branch,
            SchemaMeta::doc_text(&case.element.annotations),
            deprecated.as_ref(),
        );
        Ok(branch)
    }

    fn element_schema(&self, element: &hir::ElementSpec) -> IdlcResult<Value> {
        let mut schema = match &element.ty {
            hir::ElementSpecTy::TypeSpec(spec) => self.decl_schema(spec, &element.value)?,
            hir::ElementSpecTy::ConstrTypeDcl(constr) => {
                let inline = self.inline_constr_schema(constr)?;
                SchemaMeta::apply_declarator(inline, &element.value)
            }
        };
        SchemaMeta::apply_constraints(&mut schema, element.constraints.as_deref());
        let deprecated = SchemaMeta::deprecation(&element.annotations)?;
        SchemaMeta::apply_doc_and_deprecation(
            &mut schema,
            SchemaMeta::doc_text(&element.annotations),
            deprecated.as_ref(),
        );
        Ok(schema)
    }

    fn inline_constr_schema(&self, constr: &hir::ConstrTypeDcl) -> IdlcResult<Value> {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => self.struct_schema(def),
            hir::ConstrTypeDcl::EnumDcl(def) => self.enum_schema(def),
            hir::ConstrTypeDcl::UnionDef(def) => self.union_schema(def),
            hir::ConstrTypeDcl::BitmaskDcl(def) => self.bitmask_schema(def),
            hir::ConstrTypeDcl::BitsetDcl(def) => self.bitset_schema(def),
            hir::ConstrTypeDcl::StructForwardDcl(def) => self.lookup.resolve_ref(
                self.scope,
                &hir::ScopedName {
                    name: vec![def.ident.clone()],
                    is_root: false,
                },
            ),
            hir::ConstrTypeDcl::UnionForwardDcl(def) => self.lookup.resolve_ref(
                self.scope,
                &hir::ScopedName {
                    name: vec![def.ident.clone()],
                    is_root: false,
                },
            ),
        }
    }
}
