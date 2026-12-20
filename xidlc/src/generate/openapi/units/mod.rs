//! Documents an OpenAPI document reaches through an import.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::IdlcResult;
use xidl_parser::hir;
use xidl_parser::hir::ParserProperties;
use xidl_parser::semantic::wire_shape::{ObjectShape, ValueOrigin, WireExports};

#[cfg(test)]
mod tests;

/// An imported declaration and the document version selected by its source path.
pub(super) struct ImportedSchema<'a> {
    pub(super) unit: &'a str,
    pub(super) version: Option<&'a str>,
    pub(super) path: &'a [String],
    pub(super) shape: Option<&'a ObjectShape<ValueOrigin>>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct ImportedUnit {
    #[serde(default)]
    versions: BTreeSet<String>,
    #[serde(default)]
    wire_shapes: WireExports,
}

/// Prefixes of the units a document imports.
///
/// Each unit is generated as its own document, so a reference into one is a
/// `$ref` to that document instead of a `$ref` inside the current one.
#[derive(Debug, Default, Clone)]
pub(crate) struct DocumentUnits {
    prefixes: BTreeMap<String, ImportedUnit>,
}

impl DocumentUnits {
    /// Reads the prefixes of the units `properties` imports.
    pub(crate) fn of(properties: &ParserProperties) -> IdlcResult<Self> {
        let mut prefixes = BTreeMap::new();
        if let Some(imports) = properties
            .get(crate::units::IMPORT_PROPERTY)
            .and_then(serde_json::Value::as_array)
        {
            for import in imports {
                if let Some(prefix) = import.get("prefix").and_then(serde_json::Value::as_str) {
                    prefixes.insert(prefix.to_owned(), serde_json::from_value(import.clone())?);
                }
            }
        }
        Ok(Self { prefixes })
    }

    /// A version selects the document and remains part of the schema path.
    pub(super) fn resolve<'a>(&'a self, name: &'a hir::ScopedName) -> Option<ImportedSchema<'a>> {
        let (unit, path) = name.name.split_first()?;
        if name.is_root {
            return None;
        }
        let interface = self.prefixes.get(unit)?;
        let head = path.first()?;
        let version = interface.versions.contains(head).then_some(head.as_str());
        Some(ImportedSchema {
            unit,
            version,
            path,
            shape: interface.wire_shapes.get(&path.join("::")),
        })
    }
}
