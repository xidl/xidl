//! Type and schema projections of an IDL union's shared wire layout.

use super::contexts::{FieldTypeContext, FieldZodContext, TaggedCase, TsType, ZodSchema};
use super::names::{declarator_name, ts_prop_name};
use super::type_expr::{ts_type_for_element, zod_schema_for_element};
use super::type_target::TypeRefTarget;
use xidl_parser::hir;
use xidl_parser::semantic::wire_shape::UnionLayout;

pub(super) struct TsUnion<'a> {
    pub(super) definition: &'a hir::UnionDef,
    pub(super) module_path: &'a [String],
}

impl TsUnion<'_> {
    pub(super) fn types(&self, target: TypeRefTarget) -> Vec<TsType> {
        let layout = self.definition.wire_layout();
        self.definition
            .case
            .iter()
            .map(|case| {
                let payload = ts_type_for_element(&case.element, &layout, self.module_path, target);
                let field = |prop, ty| FieldTypeContext {
                    prop,
                    ty,
                    optional: false,
                    doc: Vec::new(),
                };
                match &layout {
                    UnionLayout::Http => TsType::InlineStruct(vec![field(
                        ts_prop_name(declarator_name(&case.element.value)),
                        payload,
                    )]),
                    UnionLayout::Adjacent => TsType::InlineStruct(vec![
                        field(
                            "tag".into(),
                            TsType::InlineEnum(case.wire_labels().collect()),
                        ),
                        field("data".into(), payload),
                    ]),
                    UnionLayout::Internal { member } => TsType::Tagged {
                        member: member.clone(),
                        case: Box::new(TaggedCase {
                            labels: case.wire_labels().collect(),
                            payload,
                        }),
                    },
                }
            })
            .collect()
    }

    pub(super) fn schema(&self) -> ZodSchema {
        let layout = self.definition.wire_layout();
        let payload =
            |element: &hir::ElementSpec| zod_schema_for_element(element, &layout, self.module_path);
        if let UnionLayout::Internal { ref member } = layout {
            let cases = self
                .definition
                .case
                .iter()
                .map(|case| TaggedCase {
                    labels: case.wire_labels().collect(),
                    payload: payload(&case.element),
                })
                .collect();
            return ZodSchema::DiscriminatedUnion {
                member: member.clone(),
                cases,
            };
        }
        let variants = self
            .definition
            .case
            .iter()
            .map(|case| {
                let field = |prop, schema| FieldZodContext {
                    prop,
                    schema,
                    optional: false,
                    xjson_meta: None,
                };
                let payload = payload(&case.element);
                let fields = if layout == UnionLayout::Http {
                    vec![field(
                        ts_prop_name(declarator_name(&case.element.value)),
                        payload,
                    )]
                } else {
                    vec![
                        field("tag".into(), ZodSchema::Enum(case.wire_labels().collect())),
                        field("data".into(), payload),
                    ]
                };
                ZodSchema::Object {
                    fields,
                    is_final: false,
                }
            })
            .collect::<Vec<_>>();
        ZodSchema::Union(variants)
    }
}
