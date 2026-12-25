mod bounds;
mod constants;
mod deprecation;
mod discriminator;
mod inheritance;
mod maps;
mod recursive;
mod recursive_graph;
mod union_cases;

use crate::error::ParserResult;

pub(crate) use constants::IntegerDeclarations;
pub use constants::{INTEGER_IMPORTS_PROPERTY, IntegerExports, IntegerImports};
pub use discriminator::{STRUCT_FIELDS_PROPERTY, StructFields};
pub use maps::{MapKind, MapOrigin, MapSource, MapSourceUnit, MapSources};
pub(crate) use union_cases::{UnionCaseLabels, UnionWireTags};

pub(crate) use bounds::ContractBounds;
pub(crate) use inheritance::StructInheritance;

pub(crate) struct Analysis;

impl Analysis {
    pub(crate) fn run(
        spec: &mut crate::hir::Specification,
        imports: &IntegerImports,
    ) -> ParserResult<()> {
        ContractBounds::normalize(spec, imports)?;
        Self::structure(spec)
    }

    pub(crate) fn structure(spec: &mut crate::hir::Specification) -> ParserResult<()> {
        inheritance::analyze(spec)?;
        spec.inherit_module_deprecation();
        recursive::annotate_recursive_members(spec);
        UnionWireTags::resolve(spec);
        Ok(())
    }
}

pub use recursive::recursive_schema_types;

#[cfg(test)]
mod tests;
