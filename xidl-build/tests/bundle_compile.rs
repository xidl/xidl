//! End-to-end tests of the bundled in-process compiler backend.
#![cfg(feature = "bundle")]

use std::ffi::OsString;
use std::fs;
use xidl_build::Error;

const HELLO_WORLD_IDL: &str = include_str!("fixtures/hello_world.idl");

#[test]
fn bundle_backend_generates_openapi_artifact() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let input = scratch.path().join("hello_world.idl");
    fs::write(&input, HELLO_WORLD_IDL).expect("write input idl");

    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect("bundled openapi generation should succeed");

    let raw = fs::read_to_string(out_dir.join("openapi_hello_world.json"))
        .expect("read generated openapi artifact");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid openapi json");
    assert_eq!(parsed["openapi"], "3.1.0");
    assert!(
        parsed.pointer("/paths/~1hello/post").is_some(),
        "expected POST /hello operation in {parsed}"
    );
    assert!(
        parsed
            .pointer("/components/schemas/ComplexStruct")
            .is_some(),
        "expected ComplexStruct schema in {parsed}"
    );
}

#[test]
fn bundle_backend_accepts_a_library_directory() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    let library = scratch.path().join("library");
    fs::create_dir_all(&library).expect("create library dir");
    fs::write(
        library.join("xidl.toml"),
        "name = \"greeter\"\nversion = \"1.0.0\"\n",
    )
    .expect("write manifest");
    fs::write(library.join("hello_world.idl"), HELLO_WORLD_IDL).expect("write input idl");
    fs::write(library.join("notes.txt"), "not an input").expect("write decoy");

    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_out_dir(&out_dir)
        .compile(&[&library])
        .expect("a bundled library directory should compile");

    let entries: Vec<_> = fs::read_dir(&out_dir)
        .expect("read out_dir")
        .map(|entry| entry.expect("dir entry").file_name())
        .collect();
    assert_eq!(entries, vec![OsString::from("openapi_hello_world.json")]);
    let raw = fs::read_to_string(out_dir.join("openapi_hello_world.json"))
        .expect("read generated library artifact");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid openapi json");
    assert_eq!(parsed["openapi"], "3.1.0");
    assert!(
        parsed.pointer("/paths/~1hello/post").is_some(),
        "expected POST /hello operation in {parsed}"
    );
}

#[test]
fn bundle_backend_renames_single_document_from_library_directory() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    let library = scratch.path().join("greeter_lib");
    fs::create_dir_all(&library).expect("create library dir");
    let manifest = library.join("xidl.toml");
    fs::write(&manifest, "name = \"greeter\"\nversion = \"1.0.0\"\n").expect("write manifest");
    fs::write(library.join("hello_world.idl"), HELLO_WORLD_IDL).expect("write input idl");

    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_out_dir(&out_dir)
        .with_output_filename("greeter_openapi.json")
        .compile(&[&library])
        .expect("library directory should publish renamed openapi artifact");
    let openapi: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(out_dir.join("greeter_openapi.json")).expect("read renamed openapi"),
    )
    .expect("valid openapi json");
    assert_eq!(openapi["openapi"], "3.1.0");
    assert!(
        openapi.pointer("/paths/~1hello/post").is_some(),
        "expected POST /hello in {openapi}"
    );

    xidl_build::Builder::new()
        .with_lang("open-rpc")
        .with_out_dir(&out_dir)
        .with_output_filename("greeter_openrpc.json")
        .compile(&[&manifest])
        .expect("xidl.toml manifest should publish renamed openrpc artifact via alias");
    let openrpc: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(out_dir.join("greeter_openrpc.json")).expect("read renamed openrpc"),
    )
    .expect("valid openrpc json");
    assert_eq!(openrpc["openrpc"], "1.3.2");
    assert!(
        openrpc["methods"]
            .as_array()
            .is_some_and(|methods| !methods.is_empty()),
        "expected OpenRPC methods in {openrpc}"
    );

    let versioned_lib = scratch.path().join("versioned_lib");
    fs::create_dir_all(&versioned_lib).expect("create versioned library dir");
    fs::write(
        versioned_lib.join("xidl.toml"),
        "name = \"versioned\"\nversion = \"1.0.0\"\n",
    )
    .expect("write versioned manifest");
    fs::write(versioned_lib.join("versioned.idl"), VERSIONED_IDL).expect("write versioned idl");

    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_api_version("v1")
        .with_out_dir(&out_dir)
        .with_output_filename("versioned_lib_v1.json")
        .compile(&[&versioned_lib])
        .expect("versioned library directory with single api version should publish");
    let v1: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(out_dir.join("versioned_lib_v1.json"))
            .expect("read renamed versioned library openapi"),
    )
    .expect("valid versioned openapi json");
    assert_eq!(v1["info"]["version"], "1.0");

    let multi_err = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_out_dir(&out_dir)
        .with_output_filename("versioned_lib_all.json")
        .compile(&[&versioned_lib])
        .expect_err("versioned library directory without api version selection must fail");
    assert!(
        matches!(multi_err, Error::Compile(ref msg) if msg.contains("one document per API version")),
        "unexpected error: {multi_err:?}"
    );

    let mut entries: Vec<OsString> = fs::read_dir(&out_dir)
        .expect("read out_dir")
        .map(|entry| entry.expect("dir entry").file_name())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        vec![
            OsString::from("greeter_openapi.json"),
            OsString::from("greeter_openrpc.json"),
            OsString::from("versioned_lib_v1.json"),
        ],
        "no default artifacts or staging dirs may remain in out_dir"
    );
}

#[test]
fn bundle_backend_reports_compile_diagnostics() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let input = scratch.path().join("broken.idl");
    fs::write(&input, "interface Broken {{").expect("write input idl");

    let failure = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect_err("malformed IDL must fail bundled generation");
    match failure {
        Error::Compile(message) => {
            assert!(
                message.contains("broken.idl:") && message.contains('(') && message.ends_with(')'),
                "expected formatted diagnostic `filename: message (label)`, got: {message}"
            );
        }
        other => panic!("expected Error::Compile, got {other:?}"),
    }
}

const VERSIONED_IDL: &str = r#"
#pragma xidlc package hello_versioned

@version
enum ApiVersions {
    @rename("1.0") v1,
    @rename("2.0") v2,
};

struct Hello {
    string message;
    @added(ApiVersions::v2)
    @optional string note;
};

interface Greeter {
    @get(path = "/hello")
    Hello hello();
};
"#;

#[test]
fn bundle_backend_selects_and_renames_a_versioned_document() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let input = scratch.path().join("versioned.idl");
    fs::write(&input, VERSIONED_IDL).expect("write input idl");

    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_api_version("v1")
        .with_output_filename("api.json")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect("versioned openapi generation should succeed");

    let document = fs::read_to_string(out_dir.join("api.json")).expect("renamed document");
    let parsed: serde_json::Value = serde_json::from_str(&document).expect("valid openapi json");
    assert_eq!(parsed["info"]["version"], "1.0");
    let schemas = parsed
        .pointer("/components/schemas")
        .and_then(serde_json::Value::as_object)
        .expect("components schemas");
    let (_, hello) = schemas
        .iter()
        .find(|(name, _)| name.ends_with("Hello"))
        .unwrap_or_else(|| panic!("Hello schema missing in {parsed}"));
    let hello_props = hello["properties"]
        .as_object()
        .expect("Hello schema properties");
    assert!(hello_props.contains_key("message"));
    assert!(
        !hello_props.contains_key("note"),
        "v2 field leaked into v1: {parsed}"
    );

    // Multi-version selection via with_api_versions emits one document per requested version.
    let multi_out = scratch.path().join("multi");
    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_api_versions("v1,v2")
        .with_out_dir(&multi_out)
        .compile(&[&input])
        .expect("multi-version openapi generation should succeed");
    let v1_doc: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(multi_out.join("openapi_versioned.v1.json")).expect("read v1 doc"),
    )
    .expect("valid v1 json");
    let v2_doc: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(multi_out.join("openapi_versioned.v2.json")).expect("read v2 doc"),
    )
    .expect("valid v2 json");
    assert_eq!(v1_doc["info"]["version"], "1.0");
    assert_eq!(v2_doc["info"]["version"], "2.0");

    // Absolute output_filename writes directly to the requested path outside out_dir.
    let abs_dest = scratch.path().join("abs/published.json");
    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_api_version("v2")
        .with_output_filename(&abs_dest)
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect("absolute output_filename should succeed");
    let abs_doc: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&abs_dest).expect("read absolute output document"),
    )
    .expect("valid abs openapi json");
    assert_eq!(abs_doc["info"]["version"], "2.0");

    // Old default documents must not mask a request that emits several versions.
    fs::write(out_dir.join("openapi_versioned.json"), "stale default")
        .expect("old default document");
    let failure = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_output_filename("api.json")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect_err("several versioned documents need an explicit selection");
    match failure {
        Error::Compile(message) => assert!(
            message.contains("one document per API version"),
            "unexpected message: {message}"
        ),
        other => panic!("expected Error::Compile, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(out_dir.join("api.json")).expect("previous document"),
        document
    );
}

#[test]
fn bundle_backend_generates_and_renames_mcp_artifact() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let input = scratch.path().join("hello_world.idl");
    fs::write(&input, HELLO_WORLD_IDL).expect("write input idl");

    xidl_build::Builder::new()
        .with_lang("mcp")
        .with_out_dir(&out_dir)
        .with_output_filename("tools.json")
        .compile(&[&input])
        .expect("bundled mcp generation should succeed");

    let entries: Vec<OsString> = fs::read_dir(&out_dir)
        .expect("read out_dir")
        .map(|entry| entry.expect("dir entry").file_name())
        .collect();
    assert_eq!(entries, vec![OsString::from("tools.json")]);

    let raw = fs::read_to_string(out_dir.join("tools.json")).expect("read renamed mcp artifact");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid mcp json");
    assert_eq!(parsed["mcp_schema_version"], "2025-03-26");
    assert_eq!(parsed["server"]["name"], "hello_world");
    let tools = parsed["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(
        names,
        vec!["HelloWorld_getComplexStructs", "HelloWorld_sayHello"]
    );
    assert!(
        tools[0]
            .pointer("/outputSchema/$defs/ComplexStruct")
            .is_some(),
        "expected ComplexStruct in outputSchema.$defs: {parsed}"
    );
    assert!(
        tools[0]
            .pointer("/outputSchema/$defs/SimpleStruct")
            .is_some(),
        "expected transitive SimpleStruct in outputSchema.$defs: {parsed}"
    );
}
