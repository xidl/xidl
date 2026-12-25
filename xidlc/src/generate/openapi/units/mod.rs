//! Documents an OpenAPI document reaches through an import.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::IdlcResult;
use xidl_parser::hir;
use xidl_parser::hir::ParserProperties;
use xidl_parser::semantic::MapSources;

#[cfg(test)]
mod tests;

/// An imported declaration and the document version selected by its source path.
pub(super) struct ImportedSchema<'a> {
    pub(super) unit: &'a str,
    pub(super) version: Option<&'a str>,
    pub(super) path: &'a [String],
}

/// Prefixes of the units a document imports.
///
/// Each unit is generated as its own document, so a reference into one is a
/// `$ref` to that document instead of a `$ref` inside the current one.
#[derive(Debug, Default, Clone)]
pub(crate) struct DocumentUnits {
    prefixes: BTreeMap<String, BTreeSet<String>>,
    pub(super) maps: MapSources,
    pub(super) preserve_exports: bool,
}

impl DocumentUnits {
    /// Reads the prefixes of the units `properties` imports.
    pub(crate) fn of(properties: &ParserProperties) -> IdlcResult<Self> {
        let mut units = Self {
            preserve_exports: properties
                .get(crate::units::IMPORTED_PROPERTY)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or_default(),
            ..Default::default()
        };
        for import in properties
            .get(crate::units::IMPORT_PROPERTY)
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            let import: crate::jsonrpc::UnitImport = serde_json::from_value(import.clone())?;
            let versions: BTreeSet<_> = import.versions.into_iter().collect();
            units
                .maps
                .bind(&import.prefix, &import.maps, |name| versions.contains(name));
            units.prefixes.insert(import.prefix, versions);
        }
        Ok(units)
    }

    /// A version selects the document and remains part of the schema path.
    pub(super) fn resolve<'a>(&self, name: &'a hir::ScopedName) -> Option<ImportedSchema<'a>> {
        let (unit, path) = name.name.split_first()?;
        if name.is_root {
            return None;
        }
        let versions = self.prefixes.get(unit)?;
        let head = path.first()?;
        let version = versions.contains(head).then_some(head.as_str());
        Some(ImportedSchema {
            unit,
            version,
            path,
        })
    }
}
