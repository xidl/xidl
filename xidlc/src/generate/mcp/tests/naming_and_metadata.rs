//! Tests for MCP tool naming, server metadata, imports, versioning, and errors.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::json;
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{JsonRpcDocumentMeta, JsonRpcHirDocument};

use super::super::tools::ToolRenderer;
use super::super::units::DocumentUnits;
use super::super::{MCP_SCHEMA_VERSION, McpDocument, RenderOptions};
use super::{find_tool, generate_mcp_files, generate_single};

#[test]
fn sanitizes_tool_names_and_sorts_deterministically() {
    assert_eq!(ToolRenderer::sanitize_name("a.b.c"), "a_b_c");
    assert_eq!(ToolRenderer::sanitize_name("a::b::c"), "a_b_c");
    assert_eq!(
        ToolRenderer::sanitize_name("mod-1.Svc/op!"),
        "mod-1_Svc_op_"
    );
    assert_eq!(ToolRenderer::sanitize_name(""), "tool");

    let source = r#"
        #pragma xidlc package demo_pkg
        #pragma xidlc version 2.3.4

        module billing {
            interface Ledger {
                void z_op();
                void a_op();
            };
        };
    "#;
    let (path, doc) = generate_single(source, "ledger.idl");
    assert_eq!(path, "mcp_ledger.json");
    assert_eq!(doc["mcp_schema_version"], MCP_SCHEMA_VERSION);
    assert_eq!(doc["server"]["name"], "demo_pkg");
    assert_eq!(doc["server"]["version"], "2.3.4");

    let tools = doc["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(names, vec!["billing_Ledger_a_op", "billing_Ledger_z_op"]);
    assert_eq!(tools[0]["x-xidl-method"], "billing.Ledger.a_op");
    assert!(
        tools[0].get("outputSchema").is_none(),
        "void op must omit outputSchema"
    );
    assert!(
        tools[0]["inputSchema"].get("required").is_none(),
        "empty inputSchema must omit required"
    );
    assert!(
        tools[0]["inputSchema"].get("$defs").is_none(),
        "empty inputSchema must omit $defs"
    );
    assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);
}

#[test]
fn server_metadata_falls_back_to_stem_and_default_version() {
    let source = r#"
        interface Ping {
            boolean ok();
        };
    "#;
    let (path, doc) = generate_single(source, "dir/health_check.idl");
    assert_eq!(path, "mcp_health_check.json");
    assert_eq!(doc["server"]["name"], "health_check");
    assert_eq!(doc["server"]["version"], "0.1.0");
}

#[test]
fn renders_versioned_contracts_with_zero_dangling_refs() {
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
            int64 add(int64 a, int64 b);

            @added(ApiVersions::v2)
            Sum total(sequence<int64> values);

            @removed(ApiVersions::v2)
            int64 legacy(int64 a);
        };
    "#;

    let files = generate_mcp_files(source, "calc.idl");
    assert_eq!(files.len(), 2);

    let v1 = files
        .iter()
        .find(|f| f.path == "mcp_calc.v1.json")
        .expect("v1 file");
    assert_eq!(v1.doc["server"]["name"], "versioned_calc");
    assert_eq!(v1.doc["server"]["version"], "1.0");
    let v1_names: Vec<&str> = v1.doc["tools"]
        .as_array()
        .expect("v1 tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(v1_names, vec!["v1_Calc_add", "v1_Calc_legacy"]);

    let v2 = files
        .iter()
        .find(|f| f.path == "mcp_calc.v2.json")
        .expect("v2 file");
    assert_eq!(v2.doc["server"]["version"], "2.0");
    let total = find_tool(&v2.doc, "v2_Calc_total");
    assert_eq!(
        total["outputSchema"]["properties"]["return"]["$ref"],
        "#/$defs/v2.Sum"
    );
    assert!(
        total["outputSchema"]["$defs"]
            .as_object()
            .expect("$defs")
            .contains_key("v2.Sum")
    );
}

#[test]
fn rewrites_imported_unit_refs_and_exports_defs_when_imported() {
    let doc = JsonRpcHirDocument {
        spec: hir::Specification(vec![hir::Definition::ConstrTypeDcl(
            hir::ConstrTypeDcl::StructDcl(hir::StructDcl {
                annotations: vec![],
                ident: "Instant".to_string(),
                parent: vec![],
                member: vec![hir::Member {
                    annotations: vec![],
                    constraints: None,
                    ty: hir::TypeSpec::StringType(hir::StringType { bound: None }),
                    ident: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
                        "at".to_string(),
                    ))],
                    default: None,
                    field_id: Some(1),
                    recursive: false,
                }],
                inherited: vec![],
            }),
        )]),
        document: JsonRpcDocumentMeta {
            package: Some("timestamp".to_string()),
            version: None,
        },
        interfaces: vec![],
    };

    let props: hir::ParserProperties = serde_json::from_value(json!({
        "xidl_imported": true,
        "xidl_imports": [
            { "prefix": "models", "versions": [] },
            { "prefix": "billing", "versions": ["v1", "v2"] }
        ]
    }))
    .expect("import props");
    let units = DocumentUnits::of(&props).expect("decode units");
    assert!(units.preserve_exports());

    let options = RenderOptions {
        stem: "timestamp",
        api_version: Some("v1"),
        units: &units,
    };
    let rendered = McpDocument::render(&doc, &options).expect("render imported unit");
    assert_eq!(rendered["server"]["name"], "timestamp");
    assert_eq!(rendered["server"]["version"], "v1");
    assert!(rendered["$defs"].get("Instant").is_some());

    let mut payload = json!({
        "local": { "$ref": "#/$defs/Instant" },
        "shadowed_local": { "$ref": "#/$defs/models.LocalOverride" },
        "unversioned_module": { "$ref": "#/$defs/models.common.Invoice" },
        "unversioned_top": { "$ref": "#/$defs/models.Invoice" },
        "versioned": { "$ref": "#/$defs/billing.v2.Invoice" },
        "array_ref": [{ "$ref": "#/$defs/models.Tag" }]
    });
    let local = BTreeMap::from([
        ("Instant".to_string(), json!({ "type": "object" })),
        (
            "models.LocalOverride".to_string(),
            json!({ "type": "object" }),
        ),
    ]);
    units.rewrite(&mut payload, &local);
    assert_eq!(payload["local"]["$ref"], "#/$defs/Instant");
    assert_eq!(
        payload["shadowed_local"]["$ref"], "#/$defs/models.LocalOverride",
        "local schema sharing an imported prefix must not be rewritten"
    );
    assert_eq!(
        payload["unversioned_module"]["$ref"],
        "mcp_models.json#/$defs/common.Invoice"
    );
    assert_eq!(
        payload["unversioned_top"]["$ref"],
        "mcp_models.json#/$defs/Invoice"
    );
    assert_eq!(
        payload["versioned"]["$ref"],
        "mcp_billing.v2.json#/$defs/v2.Invoice"
    );
    assert_eq!(
        payload["array_ref"][0]["$ref"],
        "mcp_models.json#/$defs/Tag"
    );
    assert_eq!(
        units.external_ref_for_scoped(&hir::ScopedName {
            name: vec!["models".to_string(), "Tag".to_string()],
            is_root: true,
        }),
        None,
        "root-qualified ::models::Tag must not match relative import prefix"
    );

    let fallback_doc = JsonRpcHirDocument {
        spec: hir::Specification(vec![]),
        document: JsonRpcDocumentMeta::default(),
        interfaces: vec![],
    };
    let empty_units = DocumentUnits::default();
    let empty_opts = RenderOptions {
        stem: "",
        api_version: None,
        units: &empty_units,
    };
    let fallback = McpDocument::render(&fallback_doc, &empty_opts).expect("render fallback");
    assert_eq!(fallback["server"]["name"], "xidl");
    assert_eq!(fallback["server"]["version"], "0.1.0");
    assert_eq!(fallback["tools"], json!([]));
    assert!(
        fallback.get("$defs").is_none(),
        "empty fallback document must omit top-level $defs"
    );

    let bad_props: hir::ParserProperties =
        serde_json::from_value(json!({ "xidl_imports": "not-an-array" })).expect("bad props");
    let err = DocumentUnits::of(&bad_props).expect_err("malformed xidl_imports must error");
    assert!(
        matches!(
            err,
            crate::error::IdlcError::Rpc(ref message)
                if message.contains("MCP units")
                    && message.contains("xidl_imports")
                    && message.contains("invalid type")
        ),
        "expected typed MCP xidl_imports metadata error, got: {err:?}"
    );
}

#[test]
fn reports_typed_errors_for_unresolved_types_and_duplicate_flattened_maps() {
    let unresolved = r#"
        interface Broken {
            MissingType fetch();
        };
    "#;
    let err = crate::driver::Generator::new("mcp".to_string())
        .generate_from_idl(unresolved, Path::new("broken.idl"), HashMap::new())
        .err()
        .expect("unresolved type must error");
    assert!(
        matches!(
            err,
            crate::error::IdlcError::Rpc(ref message)
                if message.contains("MCP schema")
                    && message.contains("MissingType")
                    && message.contains("does not resolve")
        ),
        "expected typed MCP unresolved-type error, got: {err:?}"
    );

    let duplicate_maps = r#"
        struct BadMaps {
            @flatten map<string, string> first;
            @flatten map<string, int32> second;
        };
        interface Svc {
            BadMaps get();
        };
    "#;
    let err = crate::driver::Generator::new("mcp".to_string())
        .generate_from_idl(duplicate_maps, Path::new("bad_maps.idl"), HashMap::new())
        .err()
        .expect("duplicate flattened maps must error");
    assert!(
        matches!(
            err,
            crate::error::IdlcError::Rpc(ref message)
                if message.contains("MCP schema")
                    && message.contains("BadMaps")
                    && message.contains("multiple flattened maps")
        ),
        "expected typed MCP duplicate flattened map error, got: {err:?}"
    );
}
