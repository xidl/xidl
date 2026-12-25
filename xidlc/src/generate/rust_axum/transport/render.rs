//! Project a rendered transport module and its fields.

use super::super::render::RustAxumRenderer;
use super::super::scope::TypeScope;
use super::member::{MemberProjection, MemberProjectionTarget};
use super::model::{TransportTypeDef, TransportVariantContext, TypeRegistry};
use super::names::transport_ident;
use super::{
    MapTypeContext, TransportDirection, TransportFieldContext, TransportItemContext,
    TransportModuleContext,
};
use crate::error::IdlcResult;
use crate::generate::rust::util::{is_skipped_from_annotations, rust_ident};
use std::collections::{BTreeSet, HashSet};
use xidl_parser::hir;

/// Projects tracked declarations into one inbound or outbound transport module.
pub(super) struct TransportModuleRenderer<'a> {
    pub(super) direction: TransportDirection,
    pub(super) module_name: &'a str,
    pub(super) registry: &'a TypeRegistry,
    pub(super) module_path: &'a [String],
    pub(super) renderer: &'a RustAxumRenderer,
}

impl<'a> TransportModuleRenderer<'a> {
    /// Renders all tracked items belonging to this transport module.
    pub(super) fn render(&self, names: &BTreeSet<String>) -> IdlcResult<TransportModuleContext> {
        let mut items = Vec::new();
        for name in names {
            let Some(def) = self.registry.get(name) else {
                continue;
            };
            if let Some(record) = def.record() {
                let metadata_fields = self.exception_metadata_fields(name, def);
                items.push(self.render_struct(name, &record, &metadata_fields)?);
            } else if let TransportTypeDef::Enum(def) = def {
                items.push(self.render_enum(name, def));
            }
        }
        Ok(TransportModuleContext {
            name: self.module_name.to_string(),
            items,
        })
    }

    fn exception_metadata_fields(
        &self,
        canonical: &str,
        def: &TransportTypeDef,
    ) -> HashSet<String> {
        let TransportTypeDef::Exception(except) = def else {
            return HashSet::new();
        };
        let mut declaration = canonical
            .split("::")
            .map(str::to_string)
            .collect::<Vec<_>>();
        declaration.pop();
        let Some(rest_hir) = self.renderer.rest_hir_ref() else {
            return HashSet::new();
        };
        rest_hir
            .document
            .exceptions
            .iter()
            .find(|item| item.ident == except.ident && item.module_path == declaration)
            .map(|exception| {
                exception
                    .headers
                    .iter()
                    .chain(&exception.cookies)
                    .map(|member| member.field.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn render_struct(
        &self,
        canonical: &str,
        def: &hir::StructDcl,
        metadata_fields: &HashSet<String>,
    ) -> IdlcResult<TransportItemContext> {
        let mut output = self.module_path.to_vec();
        output.push(self.module_name.to_string());
        let mut declaration = canonical
            .split("::")
            .map(str::to_string)
            .collect::<Vec<_>>();
        declaration.pop();
        let scope = TypeScope {
            types: &self.renderer.models,
            registry: self.registry,
            declaration: &declaration,
            output: &output,
        };
        let mut fields = Vec::new();
        if let Some(parent) = def.parent.first() {
            let ty = MapTypeContext {
                direction: self.direction,
                module_name: self.module_name,
                scope,
            }
            .map(&hir::TypeSpec::ScopedName(parent.clone()), None)?;
            fields.push(TransportFieldContext {
                flatten: true,
                serde_skip: false,
                name: "base".to_string(),
                ty,
                serde_rename: None,
                optional: false,
                encode_expr: "value.base.into()".to_string(),
                decode_expr: "value.base.into()".to_string(),
            });
        }
        let target = MemberProjectionTarget {
            owner: def,
            scope,
            renderer: self.renderer,
            metadata_fields,
        };
        for member in &def.member {
            if is_skipped_from_annotations(&member.annotations) {
                continue;
            }
            for decl in &member.ident {
                fields.push(MemberProjection::new(member, target).render(
                    decl,
                    self.direction,
                    self.module_name,
                )?);
            }
        }
        Ok(TransportItemContext {
            kind: "struct".to_string(),
            transport_ident: transport_ident(canonical),
            public_path: TypeScope::relative_path(scope.output, canonical),
            has_skipped_members: def
                .member
                .iter()
                .any(|member| is_skipped_from_annotations(&member.annotations)),
            fields,
            variants: Vec::new(),
        })
    }

    fn render_enum(&self, canonical: &str, def: &hir::EnumDcl) -> TransportItemContext {
        TransportItemContext {
            kind: "enum".to_string(),
            transport_ident: transport_ident(canonical),
            public_path: format!(
                "super::{}",
                TypeScope::relative_path(self.module_path, canonical)
            ),
            has_skipped_members: false,
            fields: Vec::new(),
            variants: def
                .member
                .iter()
                .map(|item| {
                    let ident = rust_ident(&item.ident);
                    let wire =
                        hir::effective_wire_name(&item.ident, &item.annotations, &def.annotations);
                    let serde_rename = (wire != ident).then_some(wire);
                    TransportVariantContext {
                        ident,
                        serde_rename,
                    }
                })
                .collect(),
        }
    }
}
