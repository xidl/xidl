//! Keep transport member layout and owned conversions aligned with public models.

use super::super::{render::RustAxumRenderer, scope::TypeScope};
use super::{MapTypeContext, TransportDirection, TransportFieldContext, convert::OwnedConversion};
use crate::error::IdlcResult;
use crate::generate::rust::util::{array_type, declarator_dims_with_resolver, rust_ident};
use crate::generate::utils::declarator_name;
use std::collections::HashSet;
use xidl_parser::hir;

/// Record-level context shared across all members of one projected struct or exception.
#[derive(Clone, Copy)]
pub(super) struct MemberProjectionTarget<'a> {
    pub(super) owner: &'a hir::StructDcl,
    pub(super) scope: TypeScope<'a>,
    pub(super) renderer: &'a RustAxumRenderer,
    pub(super) metadata_fields: &'a HashSet<String>,
}

/// Projects a declared member using the same layout layers as its public model.
pub(super) struct MemberProjection<'a> {
    member: &'a hir::Member,
    target: MemberProjectionTarget<'a>,
}

impl<'a> MemberProjection<'a> {
    /// Shares the declaration scope and template renderer for one member.
    pub(super) fn new(member: &'a hir::Member, target: MemberProjectionTarget<'a>) -> Self {
        Self { member, target }
    }

    /// Builds the wire field and both owned conversions from its declared shape.
    pub(super) fn render(
        &self,
        decl: &hir::Declarator,
        direction: TransportDirection,
        module_name: &str,
    ) -> IdlcResult<TransportFieldContext> {
        let raw = declarator_name(decl);
        let name = rust_ident(raw);
        let wire = hir::effective_wire_name(
            raw,
            &self.member.annotations,
            &self.target.owner.annotations,
        );
        let dimensions = declarator_dims_with_resolver(decl, &self.target.scope);
        let ty = self.wire_type(&dimensions, direction, module_name)?;
        let source = format!("value.{name}");
        let conversion = OwnedConversion::new(self.target.scope, self.target.renderer);
        let converted = if self.member.is_optional() {
            let inner = self.boxed_conversion(&conversion, "value", dimensions.len())?;
            conversion.map(&source, &inner)?
        } else {
            self.boxed_conversion(&conversion, &source, dimensions.len())?
        };
        Ok(TransportFieldContext {
            flatten: crate::generate::utils::has_annotation(&self.member.annotations, "flatten"),
            serde_skip: self.target.metadata_fields.contains(raw),
            name: name.clone(),
            ty,
            serde_rename: (wire != name).then_some(wire),
            optional: self.member.is_optional(),
            encode_expr: converted.clone(),
            decode_expr: converted,
        })
    }

    fn wire_type(
        &self,
        dimensions: &[String],
        direction: TransportDirection,
        module_name: &str,
    ) -> IdlcResult<String> {
        let mut ty = MapTypeContext {
            direction,
            module_name,
            scope: self.target.scope,
        }
        .map(&self.member.ty, None)?;
        if !dimensions.is_empty() {
            ty = array_type(&ty, dimensions);
        }
        if self.member.recursive {
            ty = format!("Box<{ty}>");
        }
        if self.member.is_optional() {
            ty = format!("Option<{ty}>");
        }
        Ok(ty)
    }

    fn boxed_conversion(
        &self,
        conversion: &OwnedConversion<'_>,
        source: &str,
        dimensions: usize,
    ) -> IdlcResult<String> {
        if self.member.recursive {
            let converted =
                conversion.array(&format!("(*{source})"), &self.member.ty, dimensions)?;
            conversion.boxed(&converted)
        } else {
            conversion.array(source, &self.member.ty, dimensions)
        }
    }
}
