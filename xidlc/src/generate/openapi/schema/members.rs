//! Compose promoted fields before applying the remaining-key rule at the object boundary.

use super::{
    apply_deprecation, apply_deprecation_note, apply_schema_description, declarator_name, doc_text,
    has_annotation, schema_deprecation,
};
use crate::error::{IdlcError, IdlcResult};
use crate::generate::openapi::scope::{Declaration, SchemaScope};
use crate::openapi::RefOr;
use crate::openapi::schema::{AdditionalProperties, AllOf, Object, ObjectBuilder, Schema, Type};
use std::collections::BTreeSet;
use xidl_parser::hir;

/// A reference can stay intact unless its remaining-key rule belongs to the enclosing object.
enum Contribution {
    Values(Box<RefOr<Schema>>),
    Object(Box<Object>),
}

impl SchemaScope<'_> {
    /// Renders the complete struct at its own object boundary.
    pub(in crate::generate::openapi) fn struct_schema(
        self,
        def: &hir::StructDcl,
    ) -> IdlcResult<RefOr<Schema>> {
        self.struct_object(def, &mut BTreeSet::new())
            .map(Object::composed)
    }

    pub(in crate::generate::openapi) fn schema_for_members(
        self,
        members: &[hir::Member],
        annotations: &[hir::Annotation],
    ) -> IdlcResult<RefOr<Schema>> {
        self.member_object(members, annotations, &mut BTreeSet::new())
            .map(Object::composed)
    }

    fn struct_object(
        self,
        def: &hir::StructDcl,
        visiting: &mut BTreeSet<String>,
    ) -> IdlcResult<Object> {
        let mut object = self.member_object(&def.member, &def.annotations, visiting)?;
        for parent in &def.parent {
            if let Some(fields) = self.named_contribution(parent, visiting)? {
                object.promote(fields, std::convert::identity)?;
            } else {
                object.all_of.push(self.schema_reference(parent)?);
            }
        }
        if def.is_final() {
            object.unevaluated_properties = Some(Box::new(AdditionalProperties::FreeForm(false)));
        }
        Ok(object)
    }

    /// The tag and payload share a single boundary. A closed or collecting payload
    /// must be opened here so that its rule also sees the evaluated tag key.
    pub(super) fn case_object(self, element: &hir::ElementSpec) -> IdlcResult<Object> {
        let mut visiting = BTreeSet::new();
        let invalid = || IdlcError::rpc("schema: internal tag requires a struct payload");
        match &element.ty {
            hir::ElementSpecTy::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(def)) => {
                self.struct_object(def, &mut visiting)
            }
            hir::ElementSpecTy::TypeSpec(hir::TypeSpec::ScopedName(name)) => {
                match self.named_contribution(name, &mut visiting)? {
                    Some(Contribution::Object(object)) => Ok(*object),
                    None => {
                        let mut object = ObjectBuilder::new().schema_type(Type::Object).build();
                        object.all_of.push(self.schema_reference(name)?);
                        Ok(object)
                    }
                    Some(Contribution::Values(_)) => Err(invalid()),
                }
            }
            _ => Err(invalid()),
        }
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
                if flatten
                    && matches!(decl, hir::Declarator::SimpleDeclarator(_))
                    && let Some(fields) = self.contribution(&member.ty, visiting)?
                {
                    object.promote(fields, annotate)?;
                    continue;
                }
                let schema = self
                    .schema_for_decl(&member.ty, decl)?
                    .constrained(member.constraints.as_deref())?;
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

    fn contribution(
        self,
        ty: &hir::TypeSpec,
        visiting: &mut BTreeSet<String>,
    ) -> IdlcResult<Option<Contribution>> {
        let value = match ty {
            hir::TypeSpec::MapType(map) => self.schema_for_type(&map.value)?,
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                self.schema_for_type(ty)?
            }
            hir::TypeSpec::ScopedName(name) => return self.named_contribution(name, visiting),
            _ => return Ok(None),
        };
        Ok(Some(Contribution::Values(Box::new(value))))
    }

    /// Resolve through aliases in the declaring scope, keeping ordinary fields as references.
    fn named_contribution(
        self,
        name: &hir::ScopedName,
        visiting: &mut BTreeSet<String>,
    ) -> IdlcResult<Option<Contribution>> {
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
            Declaration::Alias(ty) => scope.contribution(ty, visiting)?,
            Declaration::Struct(def)
                if def.is_final()
                    || def
                        .members()
                        .any(|member| has_annotation(&member.annotations, "flatten")) =>
            {
                let object = scope.struct_object(def, visiting)?;
                object
                    .unevaluated_properties
                    .is_some()
                    .then(|| Contribution::Object(Box::new(object)))
            }
            Declaration::Other | Declaration::Struct(_) => None,
        };
        visiting.remove(&key);
        Ok(result)
    }
}

impl Object {
    fn promote(
        &mut self,
        contribution: Contribution,
        annotate: impl FnOnce(RefOr<Schema>) -> RefOr<Schema>,
    ) -> IdlcResult<()> {
        let value = match contribution {
            Contribution::Values(value) => *value,
            Contribution::Object(mut fields) => {
                // A closed base contributes fields, never its own closure. A
                // catch-all moves out so it cannot recheck sibling properties.
                let rule = fields.unevaluated_properties.take();
                let Some(AdditionalProperties::RefOr(value)) = rule.map(|rule| *rule) else {
                    self.all_of.push(annotate(fields.composed()));
                    return Ok(());
                };
                self.all_of.push(fields.composed());
                value
            }
        };
        if self.unevaluated_properties.is_some() {
            return Err(IdlcError::rpc(
                "schema: multiple flattened catch-all fields",
            ));
        }
        self.unevaluated_properties = Some(Box::new(annotate(value).into()));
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
