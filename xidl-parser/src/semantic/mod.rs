mod bounds;
mod constants;
mod deprecation;
mod inheritance;
mod recursive;
mod recursive_graph;
mod union_cases;
pub mod wire_shape;

use crate::error::ParserResult;

pub(crate) use constants::IntegerDeclarations;
pub use constants::{INTEGER_IMPORTS_PROPERTY, IntegerExports, IntegerImports};
pub(crate) use union_cases::{UnionCaseLabels, UnionWireTags};

pub(crate) use bounds::ContractBounds;
pub(crate) use inheritance::StructInheritance;

pub(crate) struct Analysis;

impl Analysis {
    pub(crate) fn diagnose_projection(
        spec: &mut crate::hir::Specification,
        version: Option<&str>,
        bag: &mut crate::diagnostic::DiagnosticBag,
    ) {
        let inherited = StructInheritance::collect_diagnostics(spec, bag);
        inheritance::apply(&mut spec.0, &[], &inherited);
        UnionWireTags::resolve(spec);
        wire_shape::WireShapes::collect_diagnostics(spec, version, bag);
    }

    pub(crate) fn run(
        spec: &mut crate::hir::Specification,
        imports: &IntegerImports,
    ) -> ParserResult<()> {
        ContractBounds::normalize(spec, imports)?;
        Self::structure(spec)
    }

    pub(crate) fn structure(spec: &mut crate::hir::Specification) -> ParserResult<()> {
        let mut bag = crate::diagnostic::DiagnosticBag::new();
        Self::diagnose_projection(spec, None, &mut bag);
        bag.check_errors()?;
        spec.inherit_module_deprecation();
        spec.mark_deprecated_references();
        recursive::annotate_recursive_members(spec);
        Ok(())
    }
}

pub use recursive::recursive_schema_types;

#[cfg(test)]
mod tests;
