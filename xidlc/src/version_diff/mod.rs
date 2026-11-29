use crate::error::{IdlcError, IdlcResult};
use crate::fmt::format_idl_source;
use crate::library::{LibraryLoader, ResolvedInputs};
use crate::units::{Unit, UnitGraph};
use similar::TextDiff;
use std::collections::BTreeMap;
use std::path::Path;
use xidl_parser::hir::printer::IdlPrinter;
use xidl_parser::hir::{Definition, ParserProperties, Pragma, Specification};
use xidl_parser::pipeline::Pipeline;
use xidl_parser::semantic::INTEGER_IMPORTS_PROPERTY;
use xidl_parser::versioning::{VersionId, VersioningRecord};

/// One resolved contract shared by version diff and lock operations.
pub(crate) struct LoadedContract {
    pub(crate) spec: Specification,
    pub(crate) record: VersioningRecord,
    pub(crate) imports: String,
    pub(crate) contract: String,
    pub(crate) graph: UnitGraph,
    pub(crate) resolved: ResolvedInputs,
}

impl LoadedContract {
    /// Resolves a single contract with its dependencies and mounts.
    pub(crate) fn load(path: &Path) -> IdlcResult<Self> {
        let inputs = [path.to_path_buf()];
        let resolved = LibraryLoader::new().resolve(&inputs)?;
        resolved.check_compiler()?;
        let [input] = resolved.files() else {
            return Err(IdlcError::contract(format!(
                "contract '{}' must resolve to one IDL input",
                path.display()
            )));
        };
        let graph = UnitGraph::build(resolved.files(), resolved.mounts())?;
        let unit = graph.units().last().ok_or_else(|| {
            IdlcError::contract(format!("contract '{}' has no unit", path.display()))
        })?;
        let mut resolver = crate::library::include_resolver(resolved.mounts());
        let spec = Self::lower_unit(&graph, unit, &mut *resolver)?;
        let record = VersioningRecord::analyze(&spec)?.ok_or_else(|| {
            IdlcError::contract(format!(
                "contract '{}' requires a @version enum",
                path.display()
            ))
        })?;
        let mut imports = String::new();
        for import in unit.imports() {
            imports.push_str(&format!(
                "import {};\n",
                serde_json::to_string(import.path())?
            ));
        }
        Ok(Self {
            spec,
            record,
            imports,
            contract: input
                .file_name()
                .unwrap_or(input.as_os_str())
                .to_string_lossy()
                .into_owned(),
            graph,
            resolved,
        })
    }

    /// Lowers every imported unit exactly once for canonical import evidence.
    pub(crate) fn lower_import_units(&self) -> IdlcResult<BTreeMap<String, Specification>> {
        let mut resolver = crate::library::include_resolver(self.resolved.mounts());
        let mut lowered = BTreeMap::new();
        let Some((_, dependencies)) = self.graph.units().split_last() else {
            return Ok(lowered);
        };
        for unit in dependencies {
            lowered.insert(
                unit.prefix().to_owned(),
                Self::lower_unit(&self.graph, unit, &mut *resolver)?,
            );
        }
        Ok(lowered)
    }

    /// Returns the analyzed versioning record for this contract.
    pub(crate) fn record(&self) -> &VersioningRecord {
        &self.record
    }

    /// Builds the declarations retained in a canonical projection.
    pub(crate) fn project(&self, version: VersionId) -> IdlcResult<Vec<Definition>> {
        Ok(Self::unwrap_projected(
            self.record.project(&self.spec, version)?,
        ))
    }

    /// Formats already-projected declarations with their import statements.
    pub(crate) fn format_projection(&self, definitions: Vec<Definition>) -> IdlcResult<String> {
        let body = format_idl_source(&IdlPrinter::render(&Specification(definitions)))?;
        Ok(self.imports.clone() + &body)
    }

    /// Formats a canonical projection for `version`.
    pub(crate) fn formatted_projection(&self, version: VersionId) -> IdlcResult<String> {
        self.format_projection(self.project(version)?)
    }

    /// Removes the artifact wrapper around a projected contract.
    pub(crate) fn unwrap_projected(projected: Specification) -> Vec<Definition> {
        // Projection's outer module and document version identify an artifact,
        // while the diff header or lock metadata already identifies each side.
        let mut definitions = Vec::new();
        for definition in projected.0 {
            match definition {
                Definition::Pragma(Pragma::XidlcOpenApiVersion(_)) => {}
                Definition::ModuleDcl(module) => definitions.extend(module.definition),
                definition => definitions.push(definition),
            }
        }
        definitions
    }

    /// Lowers a unit with its resolved integer declarations and includes.
    pub(crate) fn lower_unit(
        graph: &UnitGraph,
        unit: &Unit,
        resolver: &mut dyn xidl_parser::parser::IncludeResolver,
    ) -> IdlcResult<Specification> {
        let props = ParserProperties::from([(
            INTEGER_IMPORTS_PROPERTY.to_owned(),
            serde_json::to_value(graph.integer_imports(unit))?,
        )]);
        Ok(Pipeline::lower_spec(
            unit.typed_ast().clone(),
            &props,
            unit.file(),
            resolver,
        )?)
    }

    fn header(&self, version: VersionId) -> IdlcResult<String> {
        let definition = self.record.timeline().get(version).ok_or_else(|| {
            IdlcError::contract(format!(
                "version diff: contract '{}' resolved an invalid version",
                self.contract
            ))
        })?;
        Ok(format!(
            "{} @ {} ({})",
            self.contract, definition.ident, definition.value
        ))
    }
}

/// A resolved contract and its declared history for human-readable comparison.
pub(crate) struct VersionDiff {
    pub(crate) contract: LoadedContract,
}

impl VersionDiff {
    /// Resolves imports and includes using the same preparation as generation.
    pub(crate) fn from_file(path: &Path) -> IdlcResult<Self> {
        Ok(Self {
            contract: LoadedContract::load(path)?,
        })
    }

    /// Compares canonical projections; equal contracts return no output.
    pub(crate) fn compare(&self, from: &str, to: &str) -> IdlcResult<Option<String>> {
        let from_id = self.contract.record().resolve_version(from)?;
        let to_id = self.contract.record().resolve_version(to)?;
        let from_source = self.contract.formatted_projection(from_id)?;
        let to_source = self.contract.formatted_projection(to_id)?;
        let old_header = self.contract.header(from_id)?;
        let new_header = self.contract.header(to_id)?;
        let diff = TextDiff::from_lines(&from_source, &to_source)
            .unified_diff()
            .header(&old_header, &new_header)
            .to_string();
        Ok((!diff.is_empty()).then_some(diff))
    }
}

#[cfg(test)]
mod tests;
