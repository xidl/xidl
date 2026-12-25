use super::builder::UnitBuilder;
use super::error::ImportError;
use super::interface::UnitInterface;
use super::spec::{Unit, UnitImportMeta};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use xidl_parser::semantic::{IntegerImports, MapSources, StructFields};

/// The import graph of one compiler run, in dependency order.
#[derive(Debug)]
pub struct UnitGraph {
    units: Vec<Unit>,
    mounts: BTreeMap<String, PathBuf>,
    interfaces: BTreeMap<String, UnitInterface>,
}

impl UnitGraph {
    /// Resolves `inputs` into units by following their `import` declarations.
    ///
    /// Every input is a unit. Each import adds the unit it names, so the graph
    /// holds every transitively reachable file exactly once. Imports resolve
    /// against `mounts` first and against the importing file's directory
    /// afterwards, and a directory import resolves to its `index.idl`.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError`] when an input cannot be read or parsed, when an
    /// import does not resolve, when two units claim one reference prefix, or
    /// when the import graph contains a cycle.
    pub fn build(
        inputs: &[PathBuf],
        mounts: &BTreeMap<String, PathBuf>,
    ) -> Result<Self, ImportError> {
        Self::from_roots(inputs.iter().map(|file| (file, None)), mounts)
    }

    pub(crate) fn from_inputs(
        inputs: &crate::library::ResolvedInputs,
    ) -> Result<Self, ImportError> {
        let roots = inputs.files().iter().map(|file| {
            let dir = inputs.manifest_for(file).map(|manifest| manifest.dir());
            (file, dir)
        });
        Self::from_roots(roots, inputs.mounts())
    }

    fn from_roots<'a>(
        roots: impl Iterator<Item = (&'a PathBuf, Option<&'a std::path::Path>)>,
        mounts: &BTreeMap<String, PathBuf>,
    ) -> Result<Self, ImportError> {
        let mut builder = UnitBuilder::new(mounts);
        for (input, dir) in roots {
            builder.add_root(input, dir)?;
        }
        let mut graph = Self {
            units: builder.into_units(),
            mounts: mounts.clone(),
            interfaces: BTreeMap::new(),
        };
        graph.collect_interfaces()?;
        graph.validate()?;
        Ok(graph)
    }

    /// Units in dependency order: every unit follows the units it imports.
    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    /// Whether another unit imports this unit, even if it is also a root.
    pub(crate) fn is_imported(&self, unit: &Unit) -> bool {
        self.interfaces.contains_key(unit.prefix())
    }

    /// Typed generator import metadata, including declared member and version identities.
    pub fn import_meta(&self, unit: &Unit) -> Vec<UnitImportMeta> {
        unit.import_meta()
            .into_iter()
            .map(|mut meta| {
                if let Some(interface) = self.interfaces.get(&meta.prefix) {
                    interface.enrich_import(&mut meta);
                }
                meta
            })
            .collect()
    }

    /// Generator import metadata serialized for [`crate::units::IMPORT_PROPERTY`].
    pub fn import_property(&self, unit: &Unit) -> serde_json::Value {
        serde_json::to_value(self.import_meta(unit))
            .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
    }

    /// Supplies only the imported declaration contexts reachable from `unit`.
    pub fn integer_imports(&self, unit: &Unit) -> IntegerImports {
        let bindings = unit
            .imports()
            .iter()
            .map(|import| import.prefix().to_owned());
        let mut reachable: BTreeSet<String> = bindings.clone().collect();
        let mut imports = IntegerImports::new(bindings);
        for target in self.units.iter().rev() {
            if !reachable.contains(target.prefix()) {
                continue;
            }
            reachable.extend(
                target
                    .imports()
                    .iter()
                    .map(|import| import.prefix().to_owned()),
            );
            if let Some(interface) = self.interfaces.get(target.prefix()) {
                imports.bind(
                    target.prefix(),
                    interface.integer_exports(),
                    target
                        .imports()
                        .iter()
                        .map(|import| import.prefix().to_owned()),
                );
            }
        }
        imports
    }

    /// Fields exported by the direct dependencies of this unit, qualified as in IDL.
    pub(crate) fn struct_fields(&self, unit: &Unit) -> StructFields {
        let mut fields = StructFields::default();
        for import in unit.imports() {
            if let Some(interface) = self.interfaces.get(import.prefix()) {
                fields.bind(import.prefix(), &interface.struct_fields);
            }
        }
        fields
    }

    fn collect_interfaces(&mut self) -> Result<(), ImportError> {
        let imported: BTreeSet<_> = self
            .units
            .iter()
            .flat_map(|unit| unit.imports().iter().map(|import| import.prefix()))
            .collect();
        for target in &self.units {
            if imported.contains(target.prefix()) {
                let mut maps = MapSources::default();
                for import in target.imports() {
                    if let Some(dependency) = self.interfaces.get(import.prefix()) {
                        maps.bind(import.prefix(), &dependency.maps, |name| {
                            dependency.knows_version(name)
                        });
                    }
                }
                let interface =
                    UnitInterface::of(target, &self.mounts, &self.struct_fields(target), &maps)?;
                self.interfaces
                    .insert(target.prefix().to_owned(), interface);
            }
        }
        Ok(())
    }

    /// Checks every reference a unit makes against the unit it names.
    ///
    /// A reference into an imported unit must name a version that unit
    /// declares and a declaration that exists at that version, so a stale or
    /// misspelled cross-unit type fails here instead of inside a target.
    fn validate(&self) -> Result<(), ImportError> {
        for unit in &self.units {
            for reference in unit.refs() {
                if unit.import(reference.prefix()).is_none() {
                    continue;
                }
                let Some(target) = self
                    .units
                    .iter()
                    .find(|candidate| candidate.prefix() == reference.prefix())
                else {
                    continue;
                };
                let Some(interface) = self.interfaces.get(reference.prefix()) else {
                    continue;
                };
                interface.check(unit, target, reference)?;
            }
        }
        Ok(())
    }
}
