//! Compose the wire object before applying its catch-all value schema.

use super::{
    apply_deprecation, apply_deprecation_note, apply_schema_description, declarator_name, doc_text,
    has_annotation, schema_deprecation,
};
use crate::error::{IdlcError, IdlcResult};
use crate::generate::openapi::scope::{Declaration, SchemaScope};
use crate::openapi::RefOr;
use crate::openapi::schema::{AllOf, AnyOf, Object, ObjectBuilder, Schema, Type};
use std::collections::BTreeSet;
use xidl_parser::hir;

impl RefOr<Schema> {
    /// Absence is represented by the required list. A present optional value may also be null.
    fn nullable(mut self) -> Self {
        let mut union = AnyOf::with_capacity(2);
        union.default = match &mut self {
            Self::T(Schema::Object(object)) => object.default.take(),
            Self::T(Schema::AllOf(all)) => all.default.take(),
            _ => None,
        };
        union.items.push(self);
        union
            .items
            .push(ObjectBuilder::new().schema_type(Type::Null).into());
        Self::T(Schema::from(union))
    }
}

/// A flattened map consumes keys only after all declared and promoted keys are known.
struct CatchAll {
    value: RefOr<Schema>,
    fields: Option<Object>,
}

impl SchemaScope<'_> {
    pub(in crate::generate::openapi) fn schema_for_members(
        self,
        members: &[hir::Member],
        annotations: &[hir::Annotation],
        parents: &[hir::ScopedName],
    ) -> IdlcResult<RefOr<Schema>> {
        let mut visiting = BTreeSet::new();
        let object = self.member_object(members, annotations, &mut visiting)?;
        self.with_parents(object, parents, &mut visiting)
            .map(Object::composed)
    }

    fn member_object(
        self,
        members: &[hir::Member],
        annotations: &[hir::Annotation],
        visiting: &mut BTreeSet<String>,
    ) -> IdlcResult<Object> {
        let mut object = ObjectBuilder::new().schema_type(Type::Object).build();
        for member in members {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let deprecated = schema_deprecation(&member.annotations)?;
            let doc = apply_deprecation_note(doc_text(&member.annotations), deprecated.as_ref());
            let flatten = has_annotation(&member.annotations, "flatten");
            let optional = member.is_optional();
            let annotate = |schema| {
                apply_deprecation(
                    apply_schema_description(schema, doc.as_deref()),
                    deprecated.as_ref(),
                )
            };
            for decl in &member.ident {
                if flatten && let Some(mut extra) = self.catch_all(&member.ty, visiting)? {
                    extra.value = annotate(extra.value);
                    object.promote(extra)?;
                    continue;
                }
                let mut schema = self
                    .schema_for_decl(&member.ty, decl)?
                    .constrained(member.constraints.as_deref())?;
                if !flatten && optional {
                    schema = schema.nullable();
                }
                let schema = annotate(schema);
                if flatten {
                    object.all_of.push(schema);
                    continue;
                }
                let name = hir::effective_wire_name(
                    &declarator_name(decl),
                    &member.annotations,
                    annotations,
                );
                if !optional {
                    object.required.push(name.clone());
                }
                object.properties.insert(name, schema);
            }
        }
        Ok(object)
    }

    fn with_parents(
        self,
        mut object: Object,
        parents: &[hir::ScopedName],
        visiting: &mut BTreeSet<String>,
    ) -> IdlcResult<Object> {
        for parent in parents {
            if let Some(extra) = self.named_catch_all(parent, visiting)? {
                object.promote(extra)?;
            } else {
                object.all_of.push(self.schema_reference(parent)?);
            }
        }
        Ok(object)
    }

    fn catch_all(
        self,
        ty: &hir::TypeSpec,
        visiting: &mut BTreeSet<String>,
    ) -> IdlcResult<Option<CatchAll>> {
        let value = match ty {
            hir::TypeSpec::MapType(map) => self.schema_for_type(&map.value)?,
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                self.schema_for_type(ty)?
            }
            hir::TypeSpec::ScopedName(name) => return self.named_catch_all(name, visiting),
            _ => return Ok(None),
        };
        Ok(Some(CatchAll {
            value,
            fields: None,
        }))
    }

    /// A nested catch-all must move outward or it will reject the enclosing fields.
    fn named_catch_all(
        self,
        name: &hir::ScopedName,
        visiting: &mut BTreeSet<String>,
    ) -> IdlcResult<Option<CatchAll>> {
        let Some((key, declaration)) = self.declaration(name)? else {
            return Ok(None);
        };
        if !visiting.insert(key.clone()) {
            return Err(IdlcError::rpc(format!(
                "schema: flattened reference cycle at '{key}'"
            )));
        }
        let mut module: Vec<_> = key.split("::").map(str::to_owned).collect();
        module.pop();
        let scope = self.in_module(&module);
        let result = match declaration {
            Declaration::Alias(ty) => scope.catch_all(ty, visiting)?,
            Declaration::Struct(def)
                if def
                    .members()
                    .any(|member| has_annotation(&member.annotations, "flatten")) =>
            {
                let fields = scope.member_object(&def.member, &def.annotations, visiting)?;
                let mut fields = scope.with_parents(fields, &def.parent, visiting)?;
                fields.unevaluated_properties.take().map(|value| CatchAll {
                    value: *value,
                    fields: Some(fields),
                })
            }
            Declaration::Other | Declaration::Struct(_) => None,
        };
        visiting.remove(&key);
        Ok(result)
    }
}

impl Object {
    fn promote(&mut self, extra: CatchAll) -> IdlcResult<()> {
        if self.unevaluated_properties.is_some() {
            return Err(IdlcError::rpc(
                "schema: multiple flattened catch-all fields",
            ));
        }
        self.unevaluated_properties = Some(Box::new(extra.value));
        if let Some(fields) = extra.fields {
            self.all_of.push(fields.composed());
        }
        Ok(())
    }

    fn composed(mut self) -> RefOr<Schema> {
        if self.all_of.is_empty() || self.unevaluated_properties.is_some() {
            return self.into();
        }
        let mut combined = AllOf::new();
        let promoted = std::mem::take(&mut self.all_of);
        combined.items.push(self.into());
        combined.items.extend(promoted);
        RefOr::T(Schema::from(combined))
    }
}
