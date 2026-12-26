//! Tests for MCP tool annotations, streams, deprecations, flatten, and primitives.

use std::collections::HashMap;
use std::path::Path;

use serde_json::json;

use super::{find_tool, generate_single};

#[test]
fn infers_mcp_tool_annotations_deprecations_attributes_and_streams() {
    let source = r#"
        interface Items {
            /// Fetch an item by id.
            @get(path = "/items/{id}")
            string get_item(string id);

            @head(path = "/items/{id}")
            void head_item(string id);

            @options(path = "/items")
            void options_items();

            @put(path = "/items/{id}")
            string replace_item(string id, string body);

            @delete(path = "/items/{id}")
            void delete_item(string id);

            @post(path = "/items")
            string create_item(string body);

            /// Deprecated query.
            @deprecated(since = "2026-01-01")
            string legacy_search(string q);

            readonly attribute string version;
            attribute int32 concurrency;

            @server_stream
            void watch_events(in string topic, out string event);

            @client_stream
            int32 ingest(in string chunk);

            @bidi_stream
            void chat(in string msg, out string reply);

            @server_stream
            readonly attribute string status;

            @server_stream
            attribute string live_topic;
        };
    "#;

    let (_, doc) = generate_single(source, "items.idl");

    let expected_read_only = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
    });
    assert_eq!(
        find_tool(&doc, "Items_get_item")["annotations"],
        expected_read_only
    );
    assert_eq!(
        find_tool(&doc, "Items_head_item")["annotations"],
        expected_read_only
    );
    assert_eq!(
        find_tool(&doc, "Items_options_items")["annotations"],
        expected_read_only
    );
    assert_eq!(
        find_tool(&doc, "Items_replace_item")["annotations"],
        json!({ "readOnlyHint": false, "idempotentHint": true })
    );
    assert_eq!(
        find_tool(&doc, "Items_delete_item")["annotations"],
        json!({
            "readOnlyHint": false,
            "destructiveHint": true,
            "idempotentHint": true,
        })
    );
    assert!(
        find_tool(&doc, "Items_create_item")
            .get("annotations")
            .is_none(),
        "@post must not emit annotations"
    );

    let legacy_tool = find_tool(&doc, "Items_legacy_search");
    assert_eq!(legacy_tool["x-xidl-deprecated"], true);
    assert!(
        legacy_tool["x-xidl-deprecated-note"]
            .as_str()
            .expect("note")
            .contains("2026-01-01T00:00:00Z")
    );
    assert!(
        legacy_tool["description"]
            .as_str()
            .expect("description")
            .contains("Deprecated query.")
    );

    let attr_get = find_tool(&doc, "Items_get_attribute_version");
    assert_eq!(attr_get["annotations"], expected_read_only);
    assert_eq!(attr_get["inputSchema"]["properties"], json!({}));
    assert_eq!(
        attr_get["outputSchema"]["properties"]["return"]["type"],
        "string"
    );

    let attr_set = find_tool(&doc, "Items_set_attribute_concurrency");
    assert!(attr_set.get("annotations").is_none());
    assert!(attr_set.get("outputSchema").is_none());
    assert_eq!(
        attr_set["inputSchema"]["properties"]["concurrency"]["type"],
        "integer"
    );
    assert_eq!(attr_set["inputSchema"]["required"], json!(["concurrency"]));

    let stream = |mode: &str| json!({ "mode": mode, "codec": "json", "delivery": "direct" });
    assert_eq!(
        find_tool(&doc, "Items_watch_events")["x-xidl-stream"],
        stream("server")
    );
    assert_eq!(
        find_tool(&doc, "Items_ingest")["x-xidl-stream"],
        stream("client")
    );
    assert_eq!(
        find_tool(&doc, "Items_chat")["x-xidl-stream"],
        stream("bidi")
    );
    assert_eq!(
        find_tool(&doc, "Items_get_attribute_status")["x-xidl-stream"],
        stream("server")
    );
    assert_eq!(
        find_tool(&doc, "Items_get_attribute_live_topic")["x-xidl-stream"],
        stream("server")
    );
    let watched_rw_set_count = doc["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter(|tool| tool["name"] == "Items_set_attribute_live_topic")
        .count();
    assert_eq!(watched_rw_set_count, 1);
    assert!(
        doc["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .all(|tool| tool["name"] != "Items_set_attribute_status"),
        "AttributeStreamSource must not be emitted as a separate tool"
    );
}

#[test]
fn handles_optional_flatten_typedef_flatten_and_allof_composition() {
    let source = r#"
        struct Meta {
            string trace_id;
        };
        typedef Meta MetaAlias;
        typedef map<string, boolean> FlagMap;

        @http
        union Choice switch (ContentType) {
            case ContentType::Json: string alpha;
            case ContentType::OctetStream: int32 beta;
        };

        struct Composed {
            @optional @flatten MetaAlias meta;
            @flatten FlagMap flags;
            @flatten Choice choice;
            string name;
        };

        interface Svc {
            Composed get();
        };
    "#;
    let (_, doc) = generate_single(source, "composed.idl");
    let tool = find_tool(&doc, "Svc_get");
    let defs = tool["outputSchema"]["$defs"].as_object().expect("$defs");
    let composed = &defs["Composed"];
    assert_eq!(composed["type"], "object");
    let branches = composed["allOf"].as_array().expect("allOf branches");
    assert_eq!(branches.len(), 2);
    assert_eq!(branches[0]["properties"]["trace_id"]["type"], "string");
    assert_eq!(branches[0]["required"], json!(["name"]));
    assert_eq!(branches[1]["$ref"], "#/$defs/Choice");
    assert_eq!(composed["unevaluatedProperties"]["type"], "boolean");

    let choice_branches = defs["Choice"]["oneOf"].as_array().expect("Choice oneOf");
    assert_eq!(choice_branches.len(), 2);
    assert_eq!(choice_branches[0]["required"], json!(["alpha"]));
    assert_eq!(choice_branches[1]["required"], json!(["beta"]));
}

#[test]
fn handles_inherited_bare_and_invalid_deprecations_and_param_constraints() {
    let source = r#"
        @deprecated(since = "2025-06-01")
        module legacy_mod {
            @deprecated
            struct OldStruct {
                @deprecated
                string old_field;
            };

            interface LegacyApi {
                void inherited_op(
                    @rename("query_text")
                    @default("hello")
                    @deprecated
                    string q,
                    @range(min = 1, max = 10)
                    @min(2)
                    @max(8)
                    int32 count,
                    @default(true)
                    boolean enabled,
                    @default(0.5)
                    double weight
                );

                @deprecated
                OldStruct bare_deprecated();
            };
        };
    "#;
    let (_, doc) = generate_single(source, "deprecated.idl");

    let inherited = find_tool(&doc, "legacy_mod_LegacyApi_inherited_op");
    assert_eq!(inherited["x-xidl-deprecated"], true);
    assert!(
        inherited["x-xidl-deprecated-note"]
            .as_str()
            .expect("inherited note")
            .contains("2025-06-01T00:00:00Z")
    );
    let props = &inherited["inputSchema"]["properties"];
    assert_eq!(props["query_text"]["default"], "hello");
    assert_eq!(props["query_text"]["deprecated"], true);
    assert_eq!(props["count"]["minimum"], 2);
    assert_eq!(props["count"]["maximum"], 8);
    assert_eq!(props["enabled"]["default"], true);
    assert_eq!(props["weight"]["default"], 0.5);

    let bare = find_tool(&doc, "legacy_mod_LegacyApi_bare_deprecated");
    assert_eq!(bare["x-xidl-deprecated"], true);
    assert!(
        bare.get("x-xidl-deprecated-note").is_none(),
        "bare @deprecated must not emit x-xidl-deprecated-note"
    );
    let old_struct = &bare["outputSchema"]["$defs"]["legacy_mod.OldStruct"];
    assert_eq!(old_struct["deprecated"], true);
    assert_eq!(old_struct["properties"]["old_field"]["deprecated"], true);

    let invalid = r#"
        interface BadDep {
            @deprecated(since = "not-a-date")
            void run();
        };
    "#;
    let err = crate::driver::Generator::new("mcp".to_string())
        .generate_from_idl(invalid, Path::new("bad_dep.idl"), HashMap::new())
        .err()
        .expect("invalid @deprecated must error");
    assert!(
        matches!(
            err,
            crate::error::IdlcError::Rpc(ref message) if message.contains("MCP @deprecated")
        ),
        "expected typed MCP deprecation error, got: {err:?}"
    );
}

#[test]
fn renders_all_primitives_bitsets_exceptions_natives_and_typedef_structs() {
    let source = r#"
        native OpaqueHandle;

        bitset FeatureBits {
            bitfield<3> mode;
        };

        exception NotFound {
            string resource;
        };

        typedef struct InlineBox {
            int32 size;
        } BoxAlias;

        typedef int32 FixedRow[4];

        struct ScalarBag {
            uint8 u8_val;
            uint16 u16_val;
            uint32 u32_val;
            uint64 u64_val;
            int8 i8_val;
            int16 i16_val;
            int32 i32_val;
            int64 i64_val;
            double dbl_val;
            char ch_val;
            wchar wch_val;
            boolean bool_val;
            any any_val;
            wstring<16> wstr_val;
            OpaqueHandle handle;
            FeatureBits bits;
            NotFound err;
            BoxAlias boxed;
            FixedRow row;
        };

        interface Scalars {
            ScalarBag echo(ScalarBag bag);
        };
    "#;
    let (_, doc) = generate_single(source, "scalars.idl");
    let tool = find_tool(&doc, "Scalars_echo");
    let defs = tool["inputSchema"]["$defs"].as_object().expect("$defs");
    let props = &defs["ScalarBag"]["properties"];
    for (field, format, min, max) in [
        ("u8_val", "int32", json!(0), json!(u8::MAX)),
        ("u16_val", "int32", json!(0), json!(u16::MAX)),
        ("u32_val", "int64", json!(0), json!(u32::MAX)),
        ("u64_val", "uint64", json!(0), json!(u64::MAX)),
        ("i8_val", "int32", json!(i8::MIN), json!(i8::MAX)),
        ("i16_val", "int32", json!(i16::MIN), json!(i16::MAX)),
        ("i32_val", "int32", json!(i32::MIN), json!(i32::MAX)),
        ("i64_val", "int64", json!(i64::MIN), json!(i64::MAX)),
    ] {
        assert_eq!(props[field]["type"], "integer", "type for {field}");
        assert_eq!(props[field]["format"], format, "format for {field}");
        assert_eq!(props[field]["minimum"], min, "minimum for {field}");
        assert_eq!(props[field]["maximum"], max, "maximum for {field}");
    }
    assert_eq!(props["dbl_val"]["type"], "number");
    assert_eq!(props["dbl_val"]["format"], "double");
    assert_eq!(props["ch_val"]["minLength"], 1);
    assert_eq!(props["ch_val"]["maxLength"], 1);
    assert_eq!(props["wch_val"]["minLength"], 1);
    assert_eq!(props["bool_val"]["type"], "boolean");
    assert_eq!(props["any_val"], json!({}));
    assert_eq!(props["wstr_val"]["maxLength"], 16);
    assert_eq!(defs["OpaqueHandle"], json!({}));
    assert_eq!(defs["FeatureBits"]["type"], "integer");
    assert_eq!(defs["NotFound"]["properties"]["resource"]["type"], "string");
    assert_eq!(defs["BoxAlias"]["$ref"], "#/$defs/InlineBox");
    assert_eq!(defs["InlineBox"]["properties"]["size"]["type"], "integer");
    assert_eq!(defs["FixedRow"]["minItems"], 4);
    assert_eq!(defs["FixedRow"]["maxItems"], 4);
}
