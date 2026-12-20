use super::annotations::ts_doc_lines;
use crate::error::IdlcResult;
use xidl_parser::hir;
use xidl_parser::hir::has_annotation;
use xidl_parser::semantic::wire_shape::UnionLayout;

use super::contexts::{TsType, XjsonMeta, ZodSchema};
use super::names::ts_prop_name;
use super::type_expr::{ts_type_for_decl, zod_schema_for_decl};
use super::type_target::TypeRefTarget;

pub(crate) fn struct_fields(
    members: &[hir::Member],
    container_annotations: &[hir::Annotation],
    module_path: &[String],
) -> IdlcResult<Vec<FieldDecl>> {
    let mut fields = Vec::new();
    for member in members {
        if hir::is_skipped(&member.annotations) {
            continue;
        }
        let doc = ts_doc_lines(&member.annotations)?;
        for decl in &member.ident {
            let (prop, xjson_meta) = XjsonMeta::field(decl, member, container_annotations);
            fields.push(FieldDecl {
                prop,
                ty: ts_type_for_decl(&member.ty, decl, module_path, TypeRefTarget::Types),
                schema: zod_schema_for_decl(&member.ty, decl, module_path),
                optional: member.is_optional(),
                xjson_meta,
                doc: doc.clone(),
            });
        }
    }
    Ok(fields)
}

pub(crate) struct FieldDecl {
    pub(crate) prop: String,
    pub(crate) ty: TsType,
    pub(crate) schema: ZodSchema,
    pub(crate) optional: bool,
    pub(crate) xjson_meta: Option<XjsonMeta>,
    pub(crate) doc: Vec<String>,
}

impl XjsonMeta {
    pub(super) fn field(
        decl: &hir::Declarator,
        member: &hir::Member,
        annotations: &[hir::Annotation],
    ) -> (String, Option<Self>) {
        let prop = ts_prop_name(decl.name());
        let wire = hir::effective_wire_name(decl.name(), &member.annotations, annotations);
        let meta = Self {
            name: (prop != wire).then_some(wire),
            flatten: has_annotation(&member.annotations, "flatten").then_some(true),
            omitempty: has_annotation(&member.annotations, "omitempty").then_some(true),
        };
        let annotated = meta.name.is_some() || meta.flatten.is_some() || meta.omitempty.is_some();
        (prop, annotated.then_some(meta))
    }
}

pub(super) struct InlineField<'a> {
    pub(super) member: &'a hir::Member,
    pub(super) decl: &'a hir::Declarator,
    pub(super) prop: String,
    pub(super) meta: Option<XjsonMeta>,
}

impl<'a> InlineField<'a> {
    pub(super) fn project(
        def: &'a hir::StructDcl,
        layout: Option<&UnionLayout>,
    ) -> impl Iterator<Item = Self> + use<'a> {
        // Ordinary inline types already expose wire names as their public properties.
        let model = def.is_final() || matches!(layout, Some(UnionLayout::Internal { .. }));
        def.members()
            .filter(move |member| !model || !hir::is_skipped(&member.annotations))
            .flat_map(move |member| {
                member.ident.iter().map(move |decl| {
                    let (prop, meta) = if model {
                        XjsonMeta::field(decl, member, &def.annotations)
                    } else {
                        let wire = hir::effective_wire_name(
                            decl.name(),
                            &member.annotations,
                            &def.annotations,
                        );
                        (ts_prop_name(&wire), None)
                    };
                    Self {
                        member,
                        decl,
                        prop,
                        meta,
                    }
                })
            })
    }
}
