//! JSON Schema Draft 2020-12 rendering for IDL types and scalar compounds.

mod meta;
mod objects;
mod unions;

use serde_json::{Value, json};
use xidl_parser::hir;

use crate::error::IdlcResult;

use super::catalog::TypeLookup;

pub(super) use meta::SchemaMeta;

/// Scoped builder rendering IDL declarations and types into JSON Schema values.
pub(super) struct SchemaBuilder<'a, L: TypeLookup> {
    pub(super) lookup: &'a L,
    pub(super) scope: &'a [String],
}

impl<L: TypeLookup> Clone for SchemaBuilder<'_, L> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<L: TypeLookup> Copy for SchemaBuilder<'_, L> {}

impl<'a, L: TypeLookup> SchemaBuilder<'a, L> {
    /// Creates a builder operating inside lexical `scope`.
    pub(super) fn new(lookup: &'a L, scope: &'a [String]) -> Self {
        Self { lookup, scope }
    }

    /// Renders any `hir::TypeSpec` into a JSON Schema Draft 2020-12 object.
    pub(super) fn type_schema(&self, ty: &hir::TypeSpec) -> IdlcResult<Value> {
        match ty {
            hir::TypeSpec::IntegerType(value) => Ok(Self::integer_schema(value)),
            hir::TypeSpec::FloatingPtType | hir::TypeSpec::FixedPtType(_) => {
                Ok(json!({ "type": "number", "format": "double" }))
            }
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => {
                Ok(json!({ "type": "string", "minLength": 1, "maxLength": 1 }))
            }
            hir::TypeSpec::Boolean => Ok(json!({ "type": "boolean" })),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                Ok(json!({}))
            }
            hir::TypeSpec::ScopedName(name) => self.lookup.resolve_ref(self.scope, name),
            hir::TypeSpec::SequenceType(seq) => self.sequence_schema(seq),
            hir::TypeSpec::StringType(value) => Ok(Self::string_schema(value.bound.as_ref())),
            hir::TypeSpec::WideStringType(value) => Ok(Self::string_schema(value.bound.as_ref())),
            hir::TypeSpec::MapType(map) => self.map_schema(map),
            hir::TypeSpec::TemplateType(_) => Ok(json!({ "type": "object" })),
        }
    }

    /// Renders a type paired with a declarator, applying fixed array bounds.
    pub(super) fn decl_schema(
        &self,
        ty: &hir::TypeSpec,
        decl: &hir::Declarator,
    ) -> IdlcResult<Value> {
        Ok(SchemaMeta::apply_declarator(self.type_schema(ty)?, decl))
    }

    /// Renders a `hir::EnumDcl` honoring `@rename`, `@rename_all`, and deprecations.
    pub(super) fn enum_schema(&self, def: &hir::EnumDcl) -> IdlcResult<Value> {
        let mut values = Vec::with_capacity(def.member.len());
        let mut notes = Vec::new();
        for enumerator in &def.member {
            let wire = hir::effective_wire_name(
                &enumerator.ident,
                &enumerator.annotations,
                &def.annotations,
            );
            if let Some(info) = SchemaMeta::deprecation(&enumerator.annotations)? {
                notes.push(info.enumerator_note(&wire));
            }
            values.push(Value::String(wire));
        }
        let mut schema = json!({
            "type": "string",
            "enum": values,
        });
        let deprecated = SchemaMeta::deprecation(&def.annotations)?;
        let mut lines = SchemaMeta::merge_deprecation_note(
            SchemaMeta::doc_text(&def.annotations),
            deprecated.as_ref(),
        )
        .into_iter()
        .collect::<Vec<_>>();
        lines.extend(notes);
        let description = (!lines.is_empty()).then(|| lines.join("\n"));
        if let Value::Object(ref mut map) = schema {
            if let Some(text) = description {
                map.insert("description".to_string(), Value::String(text));
            }
            if deprecated.is_some() {
                map.insert("deprecated".to_string(), Value::Bool(true));
            }
        }
        Ok(schema)
    }

    /// Renders a `hir::BitmaskDcl` as a non-negative integer schema.
    pub(super) fn bitmask_schema(&self, def: &hir::BitmaskDcl) -> IdlcResult<Value> {
        let mut schema = json!({ "type": "integer", "minimum": 0 });
        let deprecated = SchemaMeta::deprecation(&def.annotations)?;
        SchemaMeta::apply_doc_and_deprecation(
            &mut schema,
            SchemaMeta::doc_text(&def.annotations),
            deprecated.as_ref(),
        );
        Ok(schema)
    }

    /// Renders a `hir::BitsetDcl` as an integer schema.
    pub(super) fn bitset_schema(&self, def: &hir::BitsetDcl) -> IdlcResult<Value> {
        let mut schema = json!({ "type": "integer" });
        let deprecated = SchemaMeta::deprecation(&def.annotations)?;
        SchemaMeta::apply_doc_and_deprecation(
            &mut schema,
            SchemaMeta::doc_text(&def.annotations),
            deprecated.as_ref(),
        );
        Ok(schema)
    }

    pub(super) fn canonical_here(&self, ident: &str) -> String {
        let mut parts = self.scope.to_vec();
        parts.push(ident.to_string());
        parts.join("::")
    }

    fn sequence_schema(&self, seq: &hir::SequenceType) -> IdlcResult<Value> {
        let mut out = json!({
            "type": "array",
            "items": self.type_schema(&seq.ty)?,
        });
        if let Some(len) = &seq.len
            && let Some(size) = hir::const_expr_to_i64(&len.0)
            && size >= 0
        {
            out["maxItems"] = Value::Number((size as u64).into());
        }
        Ok(out)
    }

    fn map_schema(&self, map: &hir::MapType) -> IdlcResult<Value> {
        let mut out = json!({
            "type": "object",
            "additionalProperties": self.type_schema(&map.value)?,
        });
        if let Some(len) = &map.len
            && let Some(size) = hir::const_expr_to_i64(&len.0)
            && size >= 0
        {
            out["maxProperties"] = Value::Number((size as u64).into());
        }
        Ok(out)
    }

    fn string_schema(bound: Option<&hir::PositiveIntConst>) -> Value {
        let mut out = json!({ "type": "string" });
        if let Some(len) = bound
            && let Some(size) = hir::const_expr_to_i64(&len.0)
            && size >= 0
        {
            out["maxLength"] = Value::Number((size as u64).into());
        }
        out
    }

    fn integer_schema(value: &hir::IntegerType) -> Value {
        let kind = hir::IntegerKind::from_hir(value);
        let (minimum, maximum) = kind.bounds();
        let format = match value {
            hir::IntegerType::U64 => "uint64",
            hir::IntegerType::U32 | hir::IntegerType::I64 => "int64",
            _ => "int32",
        };
        json!({
            "type": "integer",
            "format": format,
            "minimum": minimum as i64,
            "maximum": maximum as u64,
        })
    }
}
