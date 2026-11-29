//! Preserve projected union tags across planning, wire decoding and rendering.

use super::{AdapterPlan, FieldCopy, Member, TypeShape, UnionLayout, UnionShape};
use crate::generate::utils::{has_annotation, union_wire::UnionWire};
use std::collections::BTreeSet;
use xidl_parser::hir;

impl UnionShape {
    pub(super) fn new(definition: &hir::UnionDef, members: Vec<Member>) -> Self {
        let case_name = |case: &hir::Case| match &case.element.value {
            hir::Declarator::SimpleDeclarator(value) => value.0.clone(),
            hir::Declarator::ArrayDeclarator(value) => value.ident.clone(),
        };
        let skipped = definition
            .case
            .iter()
            .filter(|case| hir::is_skipped(&case.element.annotations))
            .map(case_name)
            .collect::<BTreeSet<_>>();
        let layout = if has_annotation(&definition.annotations, "http") {
            UnionLayout::Http
        } else {
            UnionLayout::Tagged(
                definition
                    .case
                    .iter()
                    .map(|case| (case_name(case), UnionWire::tags(case)))
                    .collect(),
            )
        };
        Self {
            members,
            layout,
            skipped,
        }
    }

    /// A tag change requires an application decision, even if payloads match.
    pub(super) fn preserves_copies(&self, target: &Self, copies: &[FieldCopy]) -> bool {
        match (&self.layout, &target.layout) {
            (UnionLayout::Http, UnionLayout::Http) => true,
            (UnionLayout::Tagged(source), UnionLayout::Tagged(target)) => {
                copies.iter().all(|copy| {
                    match (source.get(&copy.source.name), target.get(&copy.target.name)) {
                        (Some(source), Some(target)) => {
                            source.len() == target.len()
                                && source.iter().all(|tag| target.contains(tag))
                        }
                        _ => false,
                    }
                })
            }
            _ => false,
        }
    }
}

impl AdapterPlan {
    /// The projected union in one version surface.
    pub(crate) fn union_shape(&self, version: &str, key: &str) -> Option<&UnionShape> {
        self.versions
            .iter()
            .find(|plan| plan.version.id == version)
            .and_then(|plan| plan.surface.types.get(key))
            .and_then(|shape| match shape {
                TypeShape::Union(union) => Some(union),
                _ => None,
            })
    }
}
