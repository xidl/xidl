//! Documents an OpenRPC document reaches through an import.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::IdlcResult;
use crate::units::UnitImportMeta;
use serde_json::Value;
use xidl_parser::hir::ParserProperties;

/// Imported unit prefixes and their declared API version members.
///
/// Each unit is generated as its own document, so a `$ref` to one of its
/// schemas names that document instead of the current one.
#[derive(Debug, Default, Clone)]
pub(crate) struct DocumentUnits {
    prefixes: BTreeMap<String, BTreeSet<String>>,
}

impl DocumentUnits {
    /// Reads imported unit metadata from `properties`.
    pub(crate) fn of(properties: &ParserProperties) -> IdlcResult<Self> {
        let mut prefixes = BTreeMap::new();
        for import in UnitImportMeta::try_from_properties(properties)? {
            let versions: BTreeSet<String> = import.versions.into_iter().collect();
            prefixes.insert(import.prefix, versions);
        }
        Ok(Self { prefixes })
    }

    /// Rewrites every `$ref` that names a schema of another document.
    ///
    /// A schema of the current document keeps its local `$ref`. A name whose
    /// first segment is an imported unit can only come from that unit, because
    /// the unit graph rejects a reference the imported unit does not declare.
    pub(crate) fn rewrite(&self, value: &mut Value, schemas: &BTreeMap<String, Value>) {
        match value {
            Value::Object(map) => {
                if let Some(Value::String(reference)) = map.get_mut("$ref")
                    && let Some(rewritten) = self.external_ref(reference, schemas)
                {
                    *reference = rewritten;
                }
                for nested in map.values_mut() {
                    self.rewrite(nested, schemas);
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.rewrite(item, schemas);
                }
            }
            _ => {}
        }
    }

    /// Document reference for a local `$ref` that names an imported unit.
    fn external_ref(&self, reference: &str, schemas: &BTreeMap<String, Value>) -> Option<String> {
        let name = reference.strip_prefix("#/components/schemas/")?;
        if schemas.contains_key(name) {
            return None;
        }
        let (prefix, rest) = name.split_once('.')?;
        let versions = self.prefixes.get(prefix)?;
        let version = rest
            .split_once('.')
            .map(|(head, _)| head)
            .filter(|head| versions.contains(*head));
        let document = match version {
            Some(version) => format!("openrpc_{prefix}.{version}.json"),
            None => format!("openrpc_{prefix}.json"),
        };
        Some(format!("{document}#/components/schemas/{rest}"))
    }
}
