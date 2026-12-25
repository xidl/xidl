//! Object fields and map composition across document boundaries.

use super::*;

/// A record's named fields compose independently of its optional map. The
/// outermost object applies the map once, after every named field was evaluated.
#[derive(Default)]
struct ObjectFields {
    named: Vec<RefOr<Schema>>,
    extra: Option<RefOr<Schema>>,
}

impl ObjectFields {
    fn catch_all(&mut self, value: RefOr<Schema>) -> IdlcResult<()> {
        if self.extra.replace(value).is_some() {
            return Err(IdlcError::rpc("OpenAPI: multiple flattened maps"));
        }
        Ok(())
    }

    fn include(
        &mut self,
        scope: SchemaScope<'_>,
        name: &hir::ScopedName,
        annotate: impl FnOnce(RefOr<Schema>) -> RefOr<Schema>,
    ) -> IdlcResult<()> {
        use xidl_parser::semantic::MapKind;
        let Some((kind, mut reference)) = scope.map_source(name) else {
            self.named.push(annotate(scope.schema_reference(name)?));
            return Ok(());
        };
        match kind {
            MapKind::Map => {
                reference.ref_location.push_str("/additionalProperties");
                self.catch_all(annotate(reference.into()))
            }
            MapKind::Record => {
                let mut fields = reference.clone();
                fields.ref_location.push_str("/allOf/0");
                self.named.push(annotate(fields.into()));
                reference.ref_location.push_str("/unevaluatedProperties");
                self.catch_all(reference.into())
            }
        }
    }

    fn finish(self, object: ObjectBuilder) -> RefOr<Schema> {
        if let Some(extra) = self.extra {
            // Keep all named fields addressable as a single schema, independently
            // of the map. A consumer can promote them without validating its own
            // fields against the nested map.
            let mut fields = object.build();
            fields.all_of = self.named;
            let mut outer = ObjectBuilder::new().schema_type(Type::Object).build();
            outer.all_of.push(fields.into());
            outer.unevaluated_properties = Some(Box::new(extra.into()));
            return outer.into();
        }
        if self.named.is_empty() {
            return object.into();
        }
        let mut combined = AllOf::new();
        combined.items.push(object.into());
        combined.items.extend(self.named);
        RefOr::T(Schema::from(combined))
    }
}

impl SchemaScope<'_> {
    pub(in crate::generate::openapi) fn schema_for_fields(
        self,
        members: &[hir::Member],
        container_annotations: &[hir::Annotation],
        parents: &[hir::ScopedName],
    ) -> IdlcResult<RefOr<Schema>> {
        let mut object = ObjectBuilder::new().schema_type(Type::Object);
        let mut fields = ObjectFields::default();
        for member in members {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let flatten = has_annotation(&member.annotations, "flatten");
            let optional = member.is_optional();
            let deprecated = schema_deprecation(&member.annotations)?;
            let doc = apply_deprecation_note(doc_text(&member.annotations), deprecated.as_ref());
            let annotate = |schema| {
                apply_deprecation(
                    apply_schema_description(schema, doc.as_deref()),
                    deprecated.as_ref(),
                )
            };
            for decl in &member.ident {
                if flatten && matches!(decl, hir::Declarator::SimpleDeclarator(_)) {
                    match &member.ty {
                        hir::TypeSpec::MapType(map) => {
                            fields.catch_all(annotate(self.schema_for_type(&map.value)?))?;
                            continue;
                        }
                        hir::TypeSpec::ScopedName(name) => {
                            fields.include(self, name, annotate)?;
                            continue;
                        }
                        _ => {}
                    }
                }
                let schema = annotate(
                    self.schema_for_decl(&member.ty, decl)?
                        .constrained(member.constraints.as_deref())?,
                );
                if flatten {
                    fields.named.push(schema);
                    continue;
                }
                let name = hir::effective_wire_name(
                    &declarator_name(decl),
                    &member.annotations,
                    container_annotations,
                );
                object = object.property(name.clone(), schema);
                if !optional {
                    object = object.required(name);
                }
            }
        }
        for parent in parents {
            fields.include(self, parent, std::convert::identity)?;
        }
        Ok(fields.finish(object))
    }
}
