//! Unit tests for the MCP tool schema generator backend.

mod annotations_and_edge_cases;
mod naming_and_metadata;
mod schemas;

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

pub(super) struct FileEntry {
    pub(super) path: String,
    pub(super) doc: Value,
}

pub(super) fn generate_mcp_files(source: &str, filename: &str) -> Vec<FileEntry> {
    let mut generator = crate::driver::Generator::new("mcp".to_string());
    let files = generator
        .generate_from_idl(source, Path::new(filename), HashMap::new())
        .expect("mcp generation should succeed");
    files
        .into_iter()
        .map(|file| {
            let doc: Value = serde_json::from_str(file.content()).expect("valid mcp json");
            assert_no_dangling_local_refs(&doc);
            FileEntry {
                path: file.path().to_string(),
                doc,
            }
        })
        .collect()
}

pub(super) fn generate_single(source: &str, filename: &str) -> (String, Value) {
    let mut files = generate_mcp_files(source, filename);
    assert_eq!(files.len(), 1, "expected exactly one generated MCP file");
    let entry = files.remove(0);
    (entry.path, entry.doc)
}

pub(super) fn find_tool<'a>(doc: &'a Value, name: &str) -> &'a Value {
    doc["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .find(|tool| tool["name"] == name)
        .unwrap_or_else(|| panic!("missing tool '{name}' in {doc}"))
}

pub(super) fn assert_no_dangling_local_refs(doc: &Value) {
    let tools = doc["tools"].as_array().expect("tools array");
    for tool in tools {
        for key in ["inputSchema", "outputSchema"] {
            if let Some(schema) = tool.get(key) {
                let defs = schema
                    .get("$defs")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                verify_refs_in_schema(schema, &defs, tool["name"].as_str().unwrap_or("?"), key);
            }
        }
    }
}

fn verify_refs_in_schema(
    value: &Value,
    local_defs: &serde_json::Map<String, Value>,
    tool_name: &str,
    schema_key: &str,
) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(reference)) = map.get("$ref") {
                if let Some(local_name) = reference.strip_prefix("#/$defs/") {
                    assert!(
                        local_defs.contains_key(local_name),
                        "dangling local $ref '{reference}' in {tool_name}.{schema_key}; available $defs: {:?}",
                        local_defs.keys().collect::<Vec<_>>()
                    );
                } else {
                    panic!(
                        "unexpected or malformed $ref '{reference}' in {tool_name}.{schema_key}"
                    );
                }
            }
            for nested in map.values() {
                verify_refs_in_schema(nested, local_defs, tool_name, schema_key);
            }
        }
        Value::Array(items) => {
            for item in items {
                verify_refs_in_schema(item, local_defs, tool_name, schema_key);
            }
        }
        _ => {}
    }
}
