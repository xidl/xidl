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

/// Semantic checks scoped to the imports of one compilation unit.
#[derive(Default)]
pub struct Analysis {
    wire: wire_shape::WireImports,
}

impl Analysis {
    /// Reads import metadata supplied by the compilation graph.
    pub fn from_properties(properties: &crate::hir::ParserProperties) -> ParserResult<Self> {
        Ok(Self {
            wire: wire_shape::WireImports::from_properties(properties)?,
        })
    }

    pub(crate) fn diagnose_projection(
        &self,
        spec: &mut crate::hir::Specification,
        version: Option<&str>,
        bag: &mut crate::diagnostic::DiagnosticBag,
    ) {
        let inherited = StructInheritance::collect_diagnostics(spec, bag);
        inheritance::apply(&mut spec.0, &[], &inherited);
        UnionWireTags::resolve(spec);
        self.check_wire_shapes(spec, version, bag);
    }

    pub(crate) fn run(
        &self,
        spec: &mut crate::hir::Specification,
        imports: &IntegerImports,
    ) -> ParserResult<()> {
        ContractBounds::normalize(spec, imports)?;
        self.structure(spec)
    }

    pub(crate) fn structure(&self, spec: &mut crate::hir::Specification) -> ParserResult<()> {
        let mut bag = crate::diagnostic::DiagnosticBag::new();
        self.diagnose_projection(spec, None, &mut bag);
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
