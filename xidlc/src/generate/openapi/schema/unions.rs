//! Union response schemas use the same discriminator facts as generated codecs.

use super::*;
use xidl_parser::semantic::wire_shape::UnionLayout;

impl SchemaScope<'_> {
    /// Projects case tags and payloads without introducing a target-specific layout.
    pub(crate) fn schema_for_union(self, definition: &hir::UnionDef) -> IdlcResult<RefOr<Schema>> {
        let layout = definition.wire_layout();
        let mut variants = Vec::new();
        for case in &definition.case {
            let tag = || {
                ObjectBuilder::new()
                    .schema_type(Type::String)
                    .enum_values(Some(case.wire_labels()))
            };
            let annotate = |schema: RefOr<Schema>| -> IdlcResult<_> {
                Ok(apply_schema_description(
                    schema.constrained(case.element.constraints.as_deref())?,
                    doc_text(&case.element.annotations).as_deref(),
                ))
            };
            let payload = || {
                self.schema_for_element(&case.element.ty, &case.element.value)
                    .and_then(annotate)
            };
            let branch = match &layout {
                UnionLayout::Internal { member } => {
                    let mut object = self.case_object(&case.element)?;
                    object.properties.insert(member.clone(), tag().into());
                    object.required.push(member.clone());
                    annotate(object.into())?
                }
                UnionLayout::Http => {
                    let name = declarator_name(&case.element.value);
                    ObjectBuilder::new()
                        .schema_type(Type::Object)
                        .property(name.clone(), payload()?)
                        .required(name)
                        .into()
                }
                UnionLayout::Adjacent => ObjectBuilder::new()
                    .schema_type(Type::Object)
                    .property("tag", tag())
                    .required("tag")
                    .property("data", payload()?)
                    .required("data")
                    .into(),
            };
            variants.push(branch);
        }
        let mut one_of = OneOf::new();
        one_of.items = variants;
        Ok(RefOr::T(Schema::from(one_of)))
    }
}
