//! Transitive `$defs` collection for standalone MCP tool schemas.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{Map, Value};

/// Embeds only the transitively reachable local `$defs` into a tool schema.
#[derive(Clone, Copy)]
pub(super) struct DefsCollector<'a> {
    schemas: &'a BTreeMap<String, Value>,
}

impl<'a> DefsCollector<'a> {
    /// JSON Pointer prefix for local `$defs` references inside a tool schema.
    pub(super) const LOCAL_DEF_PREFIX: &'static str = "#/$defs/";

    /// Creates a collector backed by the document's named schema catalog.
    pub(super) fn new(schemas: &'a BTreeMap<String, Value>) -> Self {
        Self { schemas }
    }

    /// Attaches a `$defs` map containing every schema transitively referenced
    /// from `root`, terminating safely on recursive or cyclic graphs.
    pub(super) fn attach_defs(&self, root: &mut Value) {
        let mut queue = VecDeque::new();
        Self::scan_refs(root, &mut queue);

        let mut visited = BTreeSet::new();
        let mut collected = BTreeMap::new();
        while let Some(name) = queue.pop_front() {
            if !visited.insert(name.clone()) {
                continue;
            }
            if let Some(schema) = self.schemas.get(&name) {
                Self::scan_refs(schema, &mut queue);
                collected.insert(name, schema.clone());
            }
        }

        if collected.is_empty() {
            return;
        }
        if let Value::Object(map) = root {
            let defs: Map<String, Value> = collected.into_iter().collect();
            map.insert("$defs".to_string(), Value::Object(defs));
        }
    }

    fn scan_refs(value: &Value, queue: &mut VecDeque<String>) {
        match value {
            Value::Object(map) => {
                if let Some(Value::String(reference)) = map.get("$ref")
                    && let Some(name) = reference.strip_prefix(Self::LOCAL_DEF_PREFIX)
                {
                    queue.push_back(name.to_string());
                }
                for nested in map.values() {
                    Self::scan_refs(nested, queue);
                }
            }
            Value::Array(items) => {
                for item in items {
                    Self::scan_refs(item, queue);
                }
            }
            _ => {}
        }
    }
}
