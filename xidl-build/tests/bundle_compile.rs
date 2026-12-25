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
    assert!(parsed["paths"].as_object().is_some_and(|p| !p.is_empty()));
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
                message.contains("broken.idl") && message.contains('(') && message.contains(')'),
                "expected formatted diagnostic with filename and label, got: {message}"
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
fn bundle_backend_forwards_openapi_version_option() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let input = scratch.path().join("stream.idl");
    fs::write(
        &input,
        "interface Events { @server_stream @get(path = \"/events\") string watch(); };\n",
    )
    .expect("write stream idl");

    xidl_build::Builder::new()
        .with_lang("openapi")
        .with_openapi_version("3.1")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect("bundled openapi 3.1 generation should succeed");

    let document = fs::read_to_string(out_dir.join("openapi_stream.json"))
        .expect("generated openapi document");
    let parsed: serde_json::Value = serde_json::from_str(&document).expect("valid openapi json");
    assert_eq!(parsed["openapi"], "3.1.0");
    let media = parsed
        .pointer("/paths/~1events/get/responses/200/content/text~1event-stream")
        .expect("sse response media");
    assert!(media.get("schema").is_some(), "{parsed}");
    assert!(media.get("itemSchema").is_none(), "{parsed}");
}

#[test]
fn bundle_backend_rejects_invalid_option_combinations() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    let input = scratch.path().join("hello_world.idl");
    fs::write(&input, HELLO_WORLD_IDL).expect("write idl");

    let non_openapi = xidl_build::Builder::new()
        .with_lang("rust")
        .with_openapi_version("3.1")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect_err("openapi version must be rejected for non-openapi targets");
    assert!(
        matches!(non_openapi, Error::Config(ref msg) if msg.contains("openapi")),
        "unexpected error: {non_openapi:?}"
    );

    let mock_on_plain = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_mock(true)
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect_err("mock must be rejected for plain targets");
    assert!(
        matches!(mock_on_plain, Error::Config(ref msg) if msg.contains("--mock")),
        "unexpected error: {mock_on_plain:?}"
    );

    let invalid_version = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_openapi_version("3.2")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect_err("unknown openapi version must fail");
    assert!(
        matches!(invalid_version, Error::Compile(ref msg) if msg.contains("3.2")),
        "unexpected error: {invalid_version:?}"
    );

    let no_sides = xidl_build::Builder::new()
        .with_lang("rust")
        .with_client(false)
        .with_server(false)
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect_err("client=false and server=false must fail");
    assert!(
        matches!(no_sides, Error::Config(ref msg) if msg.contains("client=false")),
        "unexpected error: {no_sides:?}"
    );
}
