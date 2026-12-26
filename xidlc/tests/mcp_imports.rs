//! End-to-end integration tests for MCP imports, nested modules, and scopes.
#![cfg(feature = "gen-mcp")]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use xidlc::driver::{ArgsGenerate, Driver, Generator};

fn assert_all_tool_refs_resolve(doc: &Value, doc_dir: Option<&Path>) {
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
                verify_schema_refs(schema, &defs, doc_dir, tool_name, key);
            }
        }
    }
}

fn verify_schema_refs(
    value: &Value,
    local_defs: &serde_json::Map<String, Value>,
    doc_dir: Option<&Path>,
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
                } else if let Some((file_part, fragment)) = reference.split_once('#')
                    && !file_part.is_empty()
                    && fragment.starts_with("/$defs/")
                    && let Some(dir) = doc_dir
                {
                    let target_path = dir.join(file_part);
                    let raw = fs::read_to_string(&target_path).unwrap_or_else(|err| {
                        panic!("missing external ref file {}: {err}", target_path.display())
                    });
                    let target_doc: Value =
                        serde_json::from_str(&raw).expect("valid external mcp json");
                    assert!(
                        target_doc.pointer(fragment).is_some(),
                        "dangling external $ref '{reference}' in {tool_name}.{schema_key}"
                    );
                } else {
                    panic!(
                        "unexpected or malformed $ref '{reference}' in {tool_name}.{schema_key}"
                    );
                }
            }
            for nested in map.values() {
                verify_schema_refs(nested, local_defs, doc_dir, tool_name, schema_key);
            }
        }
        Value::Array(items) => {
            for item in items {
                verify_schema_refs(item, local_defs, doc_dir, tool_name, schema_key);
            }
        }
        _ => {}
    }
}

#[test]
fn mcp_imported_units_emit_valid_cross_document_refs() {
    let root = tempfile::tempdir().expect("create fixture dir");
    let out = root.path().join("out");
    let timestamp_dir = root.path().join("timestamp");
    fs::create_dir_all(&timestamp_dir).expect("create timestamp dir");
    fs::write(
        timestamp_dir.join("index.idl"),
        r#"
#pragma xidlc package timestamp

@version
enum ApiVersions {
    @rename("1.0") v1,
    @rename("2.0") v2,
};

struct Instant {
    string at;
    @added(ApiVersions::v2)
    @optional string monotonic;
};
"#,
    )
    .expect("write timestamp/index.idl");

    fs::write(
        root.path().join("models.idl"),
        r#"
struct Tag {
    string key;
    string value;
};
"#,
    )
    .expect("write models.idl");

    let app = root.path().join("app.idl");
    fs::write(
        &app,
        r#"
#pragma xidlc package clock_app
#pragma xidlc version 1.0.0

import "timestamp";
import "models.idl";

struct Event {
    timestamp::v1::Instant at;
    sequence<models::Tag> tags;
};

interface Clock {
    @get(path = "/now")
    timestamp::v1::Instant now();

    void record(Event event);
};
"#,
    )
    .expect("write app.idl");

    let args = ArgsGenerate {
        lang: "mcp".to_string(),
        out_dir: out.to_string_lossy().into_owned(),
        client: false,
        server: false,
        dry_run: false,
        mock: false,
        api_version: None,
        api_versions: None,
        target_props: Default::default(),
        files: vec![PathBuf::from(&app)],
    };
    Driver::run(args).expect("mcp driver run with imports");

    let app_doc: Value =
        serde_json::from_str(&fs::read_to_string(out.join("mcp_app.json")).expect("read mcp_app"))
            .expect("valid mcp_app json");
    assert!(
        app_doc.get("$defs").is_none(),
        "root entry document must omit top-level $defs"
    );
    assert_all_tool_refs_resolve(&app_doc, Some(&out));

    let tools = app_doc["tools"].as_array().expect("tools");
    let now_tool = tools
        .iter()
        .find(|tool| tool["name"] == "Clock_now")
        .expect("Clock_now tool");
    assert_eq!(
        now_tool["outputSchema"]["properties"]["return"]["$ref"],
        "mcp_timestamp.v1.json#/$defs/v1.Instant"
    );

    let record_tool = tools
        .iter()
        .find(|tool| tool["name"] == "Clock_record")
        .expect("Clock_record tool");
    assert_eq!(
        record_tool["inputSchema"]["$defs"]["Event"]["properties"]["at"]["$ref"],
        "mcp_timestamp.v1.json#/$defs/v1.Instant"
    );
    assert_eq!(
        record_tool["inputSchema"]["$defs"]["Event"]["properties"]["tags"]["items"]["$ref"],
        "mcp_models.json#/$defs/Tag"
    );

    let ts_v1: Value = serde_json::from_str(
        &fs::read_to_string(out.join("mcp_timestamp.v1.json")).expect("read mcp_timestamp.v1"),
    )
    .expect("valid timestamp v1 json");
    let v1_instant = ts_v1
        .pointer("/$defs/v1.Instant")
        .expect("v1.Instant in timestamp v1");
    assert!(v1_instant["properties"].get("at").is_some());
    assert!(
        v1_instant["properties"].get("monotonic").is_none(),
        "v2 field must not leak into v1.Instant"
    );

    let ts_v2: Value = serde_json::from_str(
        &fs::read_to_string(out.join("mcp_timestamp.v2.json")).expect("read mcp_timestamp.v2"),
    )
    .expect("valid timestamp v2 json");
    assert!(
        ts_v2
            .pointer("/$defs/v2.Instant/properties/monotonic")
            .is_some(),
        "v2.Instant must include monotonic"
    );

    let models_doc: Value = serde_json::from_str(
        &fs::read_to_string(out.join("mcp_models.json")).expect("read mcp_models"),
    )
    .expect("valid models json");
    assert!(models_doc.pointer("/$defs/Tag").is_some());
}

#[test]
fn mcp_nested_modules_root_paths_interface_types_and_inout_have_no_dangling_refs() {
    let source = r#"
module audit {
    struct Envelope {
        string id;
    };
};

module service {
    interface Ledger {
        struct LocalReceipt {
            ::audit::Envelope env;
            int32 sequence_no;
        };

        LocalReceipt revise(
            in ::audit::Envelope input,
            inout int32 revision,
            @optional out string note
        );
    };
};
"#;
    let mut generator = Generator::new("mcp".to_string());
    let files = generator
        .generate_from_idl(source, Path::new("ledger.idl"), HashMap::new())
        .expect("generate nested mcp");
    assert_eq!(files.len(), 1);
    let doc: Value = serde_json::from_str(files[0].content()).expect("valid json");
    assert_all_tool_refs_resolve(&doc, None);

    let tool = &doc["tools"][0];
    assert_eq!(tool["name"], "service_Ledger_revise");
    assert_eq!(
        tool["inputSchema"]["properties"]["input"]["$ref"],
        "#/$defs/audit.Envelope"
    );
    assert_eq!(
        tool["inputSchema"]["properties"]["revision"]["type"],
        "integer"
    );
    assert!(
        tool["inputSchema"]["properties"].get("note").is_none(),
        "out-only param must not appear in inputSchema"
    );
    assert_eq!(
        tool["inputSchema"]["required"],
        serde_json::json!(["input", "revision"])
    );
    assert_eq!(
        tool["outputSchema"]["properties"]["return"]["$ref"],
        "#/$defs/service.Ledger.LocalReceipt"
    );
    assert_eq!(
        tool["outputSchema"]["properties"]["revision"]["type"],
        "integer"
    );
    assert_eq!(tool["outputSchema"]["properties"]["note"]["type"], "string");
    assert_eq!(
        tool["outputSchema"]["required"],
        serde_json::json!(["return", "revision"])
    );
    assert!(
        tool["outputSchema"]["$defs"]
            .as_object()
            .expect("$defs")
            .contains_key("audit.Envelope"),
        "transitive $ref from LocalReceipt to audit.Envelope must be embedded"
    );
}
