//! Type and schema projections of an IDL union's shared wire layout.

use super::contexts::{FieldTypeContext, FieldZodContext, TaggedCase, TsType, ZodSchema};
use super::names::{declarator_name, ts_prop_name};
use super::struct_fields::FieldDecl;
use super::type_expr::{ts_type_for_element, zod_schema_for_element};
use super::type_target::TypeRefTarget;
use crate::generate::utils::union_wire::UnionWire;
use xidl_parser::hir;
use xidl_parser::hir::has_annotation;

pub(super) struct TsUnion<'a> {
    pub(super) definition: &'a hir::UnionDef,
    pub(super) module_path: &'a [String],
}

impl TsUnion<'_> {
    pub(super) fn types(&self, target: TypeRefTarget) -> Vec<TsType> {
        let discriminator = self.definition.discriminator();
        self.definition
            .case
            .iter()
            .map(|case| {
                let element = &case.element;
                let payload =
                    || ts_type_for_element(&element.ty, &element.value, self.module_path, target);
                if let Some(member) = &discriminator {
                    let payload = match self.inline_fields(element, target) {
                        Some(fields) => TsType::InlineStruct(
                            fields
                                .map(|field| FieldTypeContext {
                                    prop: field.prop,
                                    ty: field.ty,
                                    optional: field.optional,
                                    doc: field.doc,
                                })
                                .collect(),
                        ),
                        None => payload(),
                    };
                    return TsType::Tagged {
                        member: member.clone(),
                        case: Box::new(TaggedCase {
                            labels: UnionWire::tags(case),
                            payload,
                        }),
                    };
                }
                let payload = payload();
                let fields = if has_annotation(&self.definition.annotations, "http") {
                    vec![Self::field(
                        ts_prop_name(declarator_name(&case.element.value)),
                        payload,
                    )]
                } else {
                    vec![
                        Self::field("tag".into(), TsType::InlineEnum(UnionWire::tags(case))),
                        Self::field("data".into(), payload),
                    ]
                };
                TsType::InlineStruct(fields)
            })
            .collect()
    }

    pub(super) fn schema(&self) -> ZodSchema {
        let discriminator = self.definition.discriminator();
        let payload = |case: &hir::Case| {
            zod_schema_for_element(&case.element.ty, &case.element.value, self.module_path)
        };
        if let Some(member) = &discriminator {
            let cases = self
                .definition
                .case
                .iter()
                .map(|case| TaggedCase {
                    labels: UnionWire::tags(case),
                    payload: match self.inline_fields(&case.element, TypeRefTarget::Types) {
                        Some(fields) => ZodSchema::Object(
                            fields
                                .map(|field| FieldZodContext {
                                    prop: field.prop,
                                    schema: field.schema,
                                    optional: field.optional,
                                    xjson_meta: field.xjson_meta,
                                })
                                .collect(),
                        ),
                        None => payload(case),
                    },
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
                let payload = payload(case);
                let fields = if has_annotation(&self.definition.annotations, "http") {
                    vec![Self::schema_field(
                        ts_prop_name(declarator_name(&case.element.value)),
                        payload,
                    )]
                } else {
                    vec![
                        Self::schema_field("tag".into(), ZodSchema::Enum(UnionWire::tags(case))),
                        Self::schema_field("data".into(), payload),
                    ]
                };
                ZodSchema::Object(fields)
            })
            .collect::<Vec<_>>();
        match variants.len() {
            0 => ZodSchema::Never,
            1 => variants.into_iter().next().unwrap_or(ZodSchema::Never),
            _ => ZodSchema::Union(variants),
        }
    }

    // Inline tagged cases need the same model keys and flatten metadata as named structs.
    fn inline_fields<'a>(
        &'a self,
        element: &'a hir::ElementSpec,
        target: TypeRefTarget,
    ) -> Option<impl Iterator<Item = FieldDecl> + 'a> {
        let hir::ElementSpecTy::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(record)) = &element.ty
        else {
            return None;
        };
        Some(
            record
                .members()
                .filter(|member| !hir::is_skipped(&member.annotations))
                .flat_map(move |member| {
                    FieldDecl::project(member, &record.annotations, self.module_path, target)
                }),
        )
    }

    fn field(prop: String, ty: TsType) -> FieldTypeContext {
        FieldTypeContext {
            prop,
            ty,
            optional: false,
            doc: Vec::new(),
        }
    }

    fn schema_field(prop: String, schema: ZodSchema) -> FieldZodContext {
        FieldZodContext {
            prop,
            schema,
            optional: false,
            xjson_meta: None,
        }
    }
}
