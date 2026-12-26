//! Struct, exception, inheritance, and `@flatten` object schema composition.

use std::collections::BTreeSet;

use serde_json::{Map, Value};
use xidl_parser::hir;

use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::{declarator_name, has_annotation};

use super::super::catalog::{FlattenTarget, TypeLookup};
use super::{SchemaBuilder, SchemaMeta};

/// Accumulator assembling object properties, required keys, and flattened extras.
#[derive(Default)]
pub(super) struct ObjectAccumulator {
    pub(super) properties: Map<String, Value>,
    pub(super) required: Vec<String>,
    pub(super) all_of: Vec<Value>,
    pub(super) extra_map: Option<Value>,
}

impl ObjectAccumulator {
    pub(super) fn set_extra_map(&mut self, value: Value, owner: &str) -> IdlcResult<()> {
        if self.extra_map.replace(value).is_some() {
            return Err(IdlcError::rpc(format!(
                "MCP schema: struct '{owner}' declares multiple flattened maps"
            )));
        }
        Ok(())
    }

    pub(super) fn push_property(&mut self, name: String, schema: Value, required: bool) {
        self.properties.insert(name.clone(), schema);
        if required && !self.required.contains(&name) {
            self.required.push(name);
        }
    }

    pub(super) fn finish(self) -> Value {
        if !self.all_of.is_empty() {
            let mut own = Map::new();
            own.insert("type".to_string(), Value::String("object".to_string()));
            own.insert("properties".to_string(), Value::Object(self.properties));
            if !self.required.is_empty() {
                let req = self.required.into_iter().map(Value::String).collect();
                own.insert("required".to_string(), Value::Array(req));
            }
            let mut branches = Vec::with_capacity(self.all_of.len() + 1);
            branches.push(Value::Object(own));
            branches.extend(self.all_of);

            let mut outer = Map::new();
            outer.insert("type".to_string(), Value::String("object".to_string()));
            outer.insert("allOf".to_string(), Value::Array(branches));
            let unevaluated = self.extra_map.unwrap_or(Value::Bool(false));
            outer.insert("unevaluatedProperties".to_string(), unevaluated);
            return Value::Object(outer);
        }

        let mut object = Map::new();
        object.insert("type".to_string(), Value::String("object".to_string()));
        object.insert("properties".to_string(), Value::Object(self.properties));
        if !self.required.is_empty() {
            let req = self.required.into_iter().map(Value::String).collect();
            object.insert("required".to_string(), Value::Array(req));
        }
        let additional = self.extra_map.unwrap_or(Value::Bool(false));
        object.insert("additionalProperties".to_string(), additional);
        Value::Object(object)
    }
}

/// Active state while assembling and flattening fields into an object schema.
pub(super) struct StructBuild<'a> {
    pub(super) owner: &'a str,
    pub(super) parent_optional: bool,
    pub(super) visiting: BTreeSet<String>,
    pub(super) acc: ObjectAccumulator,
}

impl<'a> StructBuild<'a> {
    pub(super) fn new(owner: &'a str) -> Self {
        Self {
            owner,
            parent_optional: false,
            visiting: BTreeSet::new(),
            acc: ObjectAccumulator::default(),
        }
    }

    pub(super) fn finish(self) -> Value {
        self.acc.finish()
    }
}

impl<L: TypeLookup> SchemaBuilder<'_, L> {
    /// Renders a complete `hir::StructDcl`, honoring inheritance and `@flatten`.
    pub(in crate::generate::mcp) fn struct_schema(
        &self,
        def: &hir::StructDcl,
    ) -> IdlcResult<Value> {
        let mut build = StructBuild::new(&def.ident);
        build.visiting.insert(self.canonical_here(&def.ident));
        self.collect_struct_fields(def, &mut build)?;
        let mut schema = build.finish();
        let deprecated = SchemaMeta::deprecation(&def.annotations)?;
        SchemaMeta::apply_doc_and_deprecation(
            &mut schema,
            SchemaMeta::doc_text(&def.annotations),
            deprecated.as_ref(),
        );
        Ok(schema)
    }

    /// Renders a `hir::ExceptDcl` as a closed object schema.
    pub(in crate::generate::mcp) fn exception_schema(
        &self,
        def: &hir::ExceptDcl,
    ) -> IdlcResult<Value> {
        let mut build = StructBuild::new(&def.ident);
        self.collect_members(&def.member, &def.annotations, &mut build)?;
        let mut schema = build.finish();
        let deprecated = SchemaMeta::deprecation(&def.annotations)?;
        SchemaMeta::apply_doc_and_deprecation(
            &mut schema,
            SchemaMeta::doc_text(&def.annotations),
            deprecated.as_ref(),
        );
        Ok(schema)
    }

    pub(super) fn collect_struct_fields(
        &self,
        def: &hir::StructDcl,
        build: &mut StructBuild<'_>,
    ) -> IdlcResult<()> {
        if !def.inherited.is_empty() {
            let all_members: Vec<hir::Member> = def.members().cloned().collect();
            return self.collect_members(&all_members, &def.annotations, build);
        }
        for parent in &def.parent {
            self.include_flattened_name(parent, build)?;
        }
        self.collect_members(&def.member, &def.annotations, build)
    }

    pub(super) fn include_flattened_name(
        &self,
        name: &hir::ScopedName,
        build: &mut StructBuild<'_>,
    ) -> IdlcResult<()> {
        match self.lookup.resolve_flatten(self.scope, name)? {
            FlattenTarget::Struct {
                canonical,
                scope,
                def,
            } => {
                if !build.visiting.insert(canonical.clone()) {
                    let dotted = canonical.replace("::", ".");
                    build.acc.all_of.push(SchemaMeta::local_ref(&dotted));
                    return Ok(());
                }
                let nested = SchemaBuilder::new(self.lookup, scope);
                let result = nested.collect_struct_fields(def, build);
                build.visiting.remove(&canonical);
                result
            }
            FlattenTarget::Map { scope, map } => {
                let nested = SchemaBuilder::new(self.lookup, scope);
                let value_schema = nested.type_schema(&map.value)?;
                build.acc.set_extra_map(value_schema, build.owner)
            }
            FlattenTarget::Ref(reference) => {
                build.acc.all_of.push(reference);
                Ok(())
            }
        }
    }

    fn collect_members(
        &self,
        members: &[hir::Member],
        container_annotations: &[hir::Annotation],
        build: &mut StructBuild<'_>,
    ) -> IdlcResult<()> {
        for member in members {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let flatten = has_annotation(&member.annotations, "flatten");
            let optional = build.parent_optional || member.is_optional();
            let deprecated = SchemaMeta::deprecation(&member.annotations)?;
            let doc = SchemaMeta::doc_text(&member.annotations);

            for decl in &member.ident {
                if flatten && matches!(decl, hir::Declarator::SimpleDeclarator(_)) {
                    let prev_optional = build.parent_optional;
                    build.parent_optional = optional;
                    let handled = self.try_flatten_member(&member.ty, build)?;
                    build.parent_optional = prev_optional;
                    if handled {
                        continue;
                    }
                }
                let mut schema = self.decl_schema(&member.ty, decl)?;
                SchemaMeta::apply_constraints(&mut schema, member.constraints.as_deref());
                SchemaMeta::apply_doc_and_deprecation(
                    &mut schema,
                    doc.clone(),
                    deprecated.as_ref(),
                );
                if flatten {
                    build.acc.all_of.push(schema);
                    continue;
                }
                let wire_name = hir::effective_wire_name(
                    declarator_name(decl),
                    &member.annotations,
                    container_annotations,
                );
                build.acc.push_property(wire_name, schema, !optional);
            }
        }
        Ok(())
    }

    fn try_flatten_member(
        &self,
        ty: &hir::TypeSpec,
        build: &mut StructBuild<'_>,
    ) -> IdlcResult<bool> {
        match ty {
            hir::TypeSpec::MapType(map) => {
                let value_schema = self.type_schema(&map.value)?;
                build.acc.set_extra_map(value_schema, build.owner)?;
                Ok(true)
            }
            hir::TypeSpec::ScopedName(name) => {
                self.include_flattened_name(name, build)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
