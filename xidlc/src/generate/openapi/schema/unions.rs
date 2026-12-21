//! Union response schemas use the same discriminator facts as generated codecs.

use super::*;
use crate::generate::utils::union_wire::UnionWire;
use crate::openapi::schema::Discriminator;

impl SchemaScope<'_> {
    /// Projects case tags and payloads without introducing a target-specific layout.
    pub(crate) fn schema_for_union(self, definition: &hir::UnionDef) -> IdlcResult<RefOr<Schema>> {
        let is_http = has_annotation(&definition.annotations, "http");
        if !is_http {
            self.note_discriminator(&definition.switch_type_spec);
        }
        let mut one_of = OneOf::new();
        one_of.discriminator = definition.discriminator().map(Discriminator::new);
        for case in &definition.case {
            let payload = match &case.element.ty {
                hir::ElementSpecTy::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(record))
                    if one_of.discriminator.is_some() =>
                {
                    self.schema_for_fields(&record.member, &record.annotations, &record.parent)?
                }
                _ => self.schema_for_element(&case.element.ty, &case.element.value)?,
            };
            let tags = UnionWire::tags(case);
            if let (Some(discriminator), RefOr::Ref(reference)) =
                (&mut one_of.discriminator, &payload)
            {
                for tag in &tags {
                    discriminator
                        .mapping
                        .insert(tag.clone(), reference.ref_location.clone());
                }
            }
            let payload = apply_schema_description(
                payload.constrained(case.element.constraints.as_deref())?,
                doc_text(&case.element.annotations).as_deref(),
            );
            let object = if is_http {
                let name = declarator_name(&case.element.value);
                ObjectBuilder::new()
                    .schema_type(Type::Object)
                    .property(name.clone(), payload)
                    .required(name)
            } else {
                let tag = ObjectBuilder::new()
                    .schema_type(Type::String)
                    .enum_values(Some(tags));
                if let Some(discriminator) = &one_of.discriminator {
                    let member = &discriminator.property_name;
                    let selector = ObjectBuilder::new()
                        .schema_type(Type::Object)
                        .property(member, tag)
                        .required(member);
                    let mut branch = AllOf::new();
                    branch.items = vec![payload, selector.into()];
                    one_of.items.push(RefOr::T(Schema::from(branch)));
                    continue;
                }
                ObjectBuilder::new()
                    .schema_type(Type::Object)
                    .property("tag", tag)
                    .required("tag")
                    .property("data", payload)
                    .required("data")
            };
            one_of.items.push(RefOr::T(Schema::from(object)));
        }
        Ok(RefOr::T(Schema::from(one_of)))
    }
}
