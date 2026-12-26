//! Snapshot tests for the built-in MCP tool schema target.
#![cfg(feature = "gen-mcp")]

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;
use xidlc::driver::{File, Generator};

fn render_files(mut files: Vec<File>) -> String {
    files.sort_by(|left, right| left.path().cmp(right.path()));
    let mut out = String::new();
    for file in files {
        let doc: Value = serde_json::from_str(file.content()).expect("valid mcp json");
        assert_all_local_refs_resolve(&doc);
        out.push_str("===============\n");
        out.push_str(file.path());
        out.push_str("\n===============\n");
        out.push_str(file.content());
        if !file.content().ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn assert_all_local_refs_resolve(doc: &Value) {
    let tools = doc["tools"].as_array().expect("tools array");
    for tool in tools {
        let tool_name = tool["name"].as_str().unwrap_or("<unnamed>");
        for key in ["inputSchema", "outputSchema"] {
            if let Some(schema) = tool.get(key) {
                let defs = schema
                    .get("$defs")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                verify_local_refs(schema, &defs, tool_name, key);
            }
        }
    }
}

fn verify_local_refs(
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
                        "dangling local $ref '{reference}' in {tool_name}.{schema_key}"
                    );
                } else {
                    panic!(
                        "unexpected or malformed $ref '{reference}' in {tool_name}.{schema_key}"
                    );
                }
            }
            for nested in map.values() {
                verify_local_refs(nested, local_defs, tool_name, schema_key);
            }
        }
        Value::Array(items) => {
            for item in items {
                verify_local_refs(item, local_defs, tool_name, schema_key);
            }
        }
        _ => {}
    }
}

#[test]
fn mcp_snapshot_comprehensive_contract() {
    let source = r#"
#pragma xidlc package task_hub
#pragma xidlc version 1.4.0

module tasks {
    /// Priority levels for queued tasks.
    @rename_all("snake_case")
    enum Priority {
        Low,
        High,
        @rename("p0_critical")
        Critical
    };

    bitmask AccessFlags {
        READ,
        WRITE
    };

    struct EntityBase {
        /// Stable record identifier.
        string id;
    };

    struct Labels {
        @optional string owner;
    };

    /// Represents a unit of work.
    @rename_all("camelCase")
    struct Task : EntityBase {
        string<120> title;
        Priority priority;
        @range(min = 1, max = 10)
        @default(3)
        int32 retries;
        @optional sequence<string, 8> tags;
        @skip string internal_token;
        @flatten Labels labels;
        @optional Task parent_task;
    };

    struct TextNote { string body; };
    struct LinkNote { string url; };

    @rename_all("snake_case")
    enum AttachmentKind {
        Text,
        Link
    };

    @discriminator("kind")
    union Attachment switch (AttachmentKind) {
        case AttachmentKind::Text: TextNote text;
        case AttachmentKind::Link: LinkNote link;
    };

    struct UnusedHelper {
        int32 value;
    };

    interface TaskService {
        /// Retrieve one task by identifier.
        @get(path = "/tasks/{id}")
        Task get_task(
            /// Task identifier to fetch.
            string id
        );

        /// Replace a task and attach an optional note.
        @put(path = "/tasks/{id}")
        Task upsert_task(
            string id,
            Task task,
            @optional Attachment attachment,
            AccessFlags flags
        );

        /// Permanently delete a task.
        @delete(path = "/tasks/{id}")
        void delete_task(string id);

        /// Legacy listing endpoint.
        @deprecated(since = "2026-01-01")
        sequence<Task> list_legacy();

        /// Watch task updates as a server stream.
        @server_stream
        void watch_tasks(in string queue, out Task update);

        readonly attribute string service_name;
    };
};
"#;
    let mut generator = Generator::new("mcp".to_string());
    let files = generator
        .generate_from_idl(source, Path::new("task_hub.idl"), HashMap::new())
        .expect("generate mcp");
    let output = render_files(files);
    insta::assert_snapshot!("mcp__comprehensive_contract", output);
}

#[test]
fn mcp_snapshot_versioned_contract() {
    let source = r#"
#pragma xidlc package versioned_calc

@version
enum ApiVersions {
    @rename("1.0") v1,
    @rename("2.0") v2,
};

struct Sum {
    int64 total;
};

interface Calc {
    /// Add two 64-bit integers.
    @get(path = "/add")
    int64 add(int64 a, int64 b);

    /// Compute the sum of a sequence of numbers.
    @added(ApiVersions::v2)
    Sum total(sequence<int64> values);

    /// Legacy single-operand operation.
    @removed(ApiVersions::v2)
    int64 legacy(int64 a);
};
"#;
    let mut generator = Generator::new("mcp".to_string());
    let files = generator
        .generate_from_idl(source, Path::new("versioned_calc.idl"), HashMap::new())
        .expect("generate versioned mcp");
    let output = render_files(files);
    insta::assert_snapshot!("mcp__versioned_contract", output);
}
