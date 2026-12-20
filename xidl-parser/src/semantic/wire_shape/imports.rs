//! Declaration metadata from the direct imports of one compilation unit.
use super::{ObjectShape, ValueOrigin, WireExports, WireShapes};
use crate::error::{ParseError, ParserResult};
use crate::hir::{ParserProperties, ScopedName, Specification};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Per-unit import metadata shared by the semantic passes and generators.
pub const IMPORT_PROPERTY: &str = "xidl_imports";

/// An imported declaration and the document version selected by its source path.
pub struct ImportedDeclaration<'a> {
    pub unit: &'a str,
    pub version: Option<&'a str>,
    pub path: &'a [String],
    pub shape: Option<&'a ObjectShape<ValueOrigin>>,
}

#[derive(Debug, Clone, Deserialize)]
struct ImportedUnit {
    #[serde(default)]
    versions: BTreeSet<String>,
    #[serde(default)]
    wire_shapes: WireExports,
}

/// Exported wire shapes and version names indexed by import prefix.
#[derive(Debug, Default, Clone)]
pub struct WireImports {
    prefixes: BTreeMap<String, ImportedUnit>,
}

impl WireImports {
    /// Extracts the direct dependencies of the current compilation unit.
    pub fn from_properties(properties: &ParserProperties) -> ParserResult<Self> {
        let mut prefixes = BTreeMap::new();
        if let Some(imports) = properties
            .get(IMPORT_PROPERTY)
            .and_then(serde_json::Value::as_array)
        {
            for import in imports {
                if let Some(prefix) = import.get("prefix").and_then(serde_json::Value::as_str) {
                    let unit = ImportedUnit::deserialize(import).map_err(|error| {
                        ParseError::Message(format!(
                            "invalid import metadata for '{prefix}': {error}"
                        ))
                    })?;
                    prefixes.insert(prefix.to_owned(), unit);
                }
            }
        }
        Ok(Self { prefixes })
    }

    /// Resolves the projected declarations using the current unit's imports.
    pub fn shapes<'a>(&'a self, spec: &'a Specification) -> WireShapes<'a> {
        WireShapes::new(spec).with_imports(
            self.prefixes
                .iter()
                .map(|(prefix, unit)| (prefix.as_str(), &unit.wire_shapes)),
        )
    }

    /// A version selects the document and remains part of the schema path.
    pub fn resolve<'a>(&'a self, name: &'a ScopedName) -> Option<ImportedDeclaration<'a>> {
        let (unit, path) = name.name.split_first()?;
        if name.is_root {
            return None;
        }
        let interface = self.prefixes.get(unit)?;
        let head = path.first()?;
        let version = interface.versions.contains(head).then_some(head.as_str());
        Some(ImportedDeclaration {
            unit,
            version,
            path,
            shape: interface.wire_shapes.get(&path.join("::")),
        })
    }
}
