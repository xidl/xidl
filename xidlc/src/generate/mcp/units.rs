//! Imported compilation units referenced by an MCP tool schema document.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use xidl_parser::hir::{self, ParserProperties};

use crate::error::{IdlcError, IdlcResult};
use crate::units::{IMPORT_PROPERTY, IMPORTED_PROPERTY, UnitImportMeta};

use super::defs::DefsCollector;

/// Imported unit prefixes, declared API versions, and export preservation flag.
///
/// Each compilation unit generates its own MCP document, so a reference to a
/// type declared in an imported unit resolves to that unit's document path.
#[derive(Debug, Default, Clone)]
pub(crate) struct DocumentUnits {
    prefixes: BTreeMap<String, BTreeSet<String>>,
    preserve_exports: bool,
}

impl DocumentUnits {
    /// Reads imported unit metadata and export flags from `properties`.
    pub(crate) fn of(properties: &ParserProperties) -> IdlcResult<Self> {
        let preserve_exports = properties
            .get(IMPORTED_PROPERTY)
            .and_then(Value::as_bool)
            .unwrap_or_default();
        let imports = UnitImportMeta::try_from_properties(properties).map_err(|err| {
            IdlcError::rpc(format!(
                "MCP units: invalid `{IMPORT_PROPERTY}` metadata: {err}"
            ))
        })?;
        let mut prefixes = BTreeMap::new();
        for import in imports {
            let versions: BTreeSet<String> = import.versions.into_iter().collect();
            prefixes.insert(import.prefix, versions);
        }
        Ok(Self {
            prefixes,
            preserve_exports,
        })
    }

    /// Returns whether this unit is imported by another unit and must export
    /// its named schemas at top-level `$defs`.
    pub(crate) fn preserve_exports(&self) -> bool {
        self.preserve_exports
    }

    /// Resolves a scoped name into an external document `$ref` when its first
    /// segment names an imported unit.
    pub(crate) fn external_ref_for_scoped(&self, name: &hir::ScopedName) -> Option<String> {
        if name.is_root {
            return None;
        }
        let (prefix, rest) = name.name.split_first()?;
        if rest.is_empty() {
            return None;
        }
        let versions = self.prefixes.get(prefix)?;
        let version = rest
            .first()
            .filter(|head| versions.contains(head.as_str()))
            .map(String::as_str);
        let document = Self::document_filename(prefix, version);
        Some(format!(
            "{document}{}{}",
            DefsCollector::LOCAL_DEF_PREFIX,
            rest.join(".")
        ))
    }

    /// Rewrites local `#/$defs/<unit>.<rest>` references targeting imported
    /// units into external document references.
    pub(crate) fn rewrite(&self, value: &mut Value, local_schemas: &BTreeMap<String, Value>) {
        match value {
            Value::Object(map) => {
                if let Some(Value::String(reference)) = map.get_mut("$ref")
                    && let Some(rewritten) = self.external_ref_for_local(reference, local_schemas)
                {
                    *reference = rewritten;
                }
                for nested in map.values_mut() {
                    self.rewrite(nested, local_schemas);
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.rewrite(item, local_schemas);
                }
            }
            _ => {}
        }
    }

    /// Computes the MCP document filename for `stem` and optional `version`.
    pub(crate) fn document_filename(stem: &str, version: Option<&str>) -> String {
        match version {
            Some(version) => format!("mcp_{stem}.{version}.json"),
            None => format!("mcp_{stem}.json"),
        }
    }

    fn external_ref_for_local(
        &self,
        reference: &str,
        local_schemas: &BTreeMap<String, Value>,
    ) -> Option<String> {
        let name = reference.strip_prefix(DefsCollector::LOCAL_DEF_PREFIX)?;
        if local_schemas.contains_key(name) {
            return None;
        }
        let (prefix, rest) = name.split_once('.')?;
        let versions = self.prefixes.get(prefix)?;
        let version = rest
            .split_once('.')
            .map(|(head, _)| head)
            .filter(|head| versions.contains(*head));
        let document = Self::document_filename(prefix, version);
        Some(format!(
            "{document}{}{rest}",
            DefsCollector::LOCAL_DEF_PREFIX
        ))
    }
}
