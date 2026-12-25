//! End-to-end tests of bundled backend options, target aliases, and error handling.
#![cfg(feature = "bundle")]

use std::fs;
use xidl_build::Error;

const HELLO_WORLD_IDL: &str = include_str!("fixtures/hello_world.idl");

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
fn bundle_backend_supports_language_aliases_sides_and_mock_consistently() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let service_input = scratch.path().join("hello_world.idl");
    fs::write(&service_input, HELLO_WORLD_IDL).expect("write service idl");
    let types_input = scratch.path().join("types.idl");
    fs::write(&types_input, "struct Greeting { string message; };\n").expect("write types idl");

    for alias in ["axum", "rs-jsonrpc"] {
        let out_dir = scratch.path().join(format!("out-{alias}"));
        xidl_build::Builder::new()
            .with_lang(alias)
            .with_client(true)
            .with_server(true)
            .with_mock(true)
            .with_out_dir(&out_dir)
            .compile(&[&service_input])
            .unwrap_or_else(|err| panic!("alias '{alias}' with mock should compile: {err}"));
        let generated = fs::read_to_string(out_dir.join("hello_world.rs"))
            .unwrap_or_else(|err| panic!("missing generated file for '{alias}': {err}"));
        assert!(
            generated.contains("automock"),
            "expected mockall::automock in generated output for '{alias}'"
        );
    }

    // Verify client-only vs server-only toggles propagate to the bundled driver.
    let server_only_dir = scratch.path().join("out-axum-server");
    xidl_build::Builder::new()
        .with_lang("axum")
        .with_client(false)
        .with_server(true)
        .with_out_dir(&server_only_dir)
        .compile(&[&service_input])
        .expect("server-only axum alias should compile");
    let server_only =
        fs::read_to_string(server_only_dir.join("hello_world.rs")).expect("read server-only");
    assert!(
        server_only.contains("pub struct HelloWorldServer"),
        "expected server struct in server-only output"
    );
    assert!(
        !server_only.contains("pub struct HelloWorldClient"),
        "client struct leaked into server-only output"
    );

    let client_only_dir = scratch.path().join("out-axum-client");
    xidl_build::Builder::new()
        .with_lang("axum")
        .with_client(true)
        .with_server(false)
        .with_out_dir(&client_only_dir)
        .compile(&[&service_input])
        .expect("client-only axum alias should compile");
    let client_only =
        fs::read_to_string(client_only_dir.join("hello_world.rs")).expect("read client-only");
    assert!(
        client_only.contains("pub struct HelloWorldClient"),
        "expected client struct in client-only output"
    );
    assert!(
        !client_only.contains("pub struct HelloWorldServer"),
        "server struct leaked into client-only output"
    );

    let rs_out = scratch.path().join("out-rs");
    xidl_build::Builder::new()
        .with_lang("rs")
        .with_client(true)
        .with_server(true)
        .with_mock(true)
        .with_out_dir(&rs_out)
        .compile(&[&types_input])
        .expect("rs alias should compile plain data types");
    let rs_generated = fs::read_to_string(rs_out.join("types.rs")).expect("missing types.rs");
    assert!(
        rs_generated.contains("Greeting"),
        "expected Greeting struct in rs output"
    );

    #[cfg(feature = "gen-typescript-rest")]
    {
        let out_dir = scratch.path().join("out-ts-rest");
        xidl_build::Builder::new()
            .with_lang("ts-rest")
            .with_client(true)
            .with_server(false)
            .with_mock(true)
            .with_out_dir(&out_dir)
            .compile(&[&service_input])
            .expect("ts-rest alias with mock should compile");
        let generated_ts: Vec<_> = fs::read_dir(&out_dir)
            .expect("read ts-rest out_dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "ts"))
            .collect();
        assert!(
            !generated_ts.is_empty(),
            "expected generated .ts artifacts for ts-rest alias"
        );
        let combined_ts: String = generated_ts
            .iter()
            .map(|path| fs::read_to_string(path).expect("read generated .ts"))
            .collect();
        assert!(
            combined_ts.contains("HelloWorld"),
            "expected HelloWorld definitions in ts-rest output"
        );
    }
}

#[test]
fn bundle_backend_rejects_invalid_option_combinations_and_preserves_io_errors() {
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
        matches!(
            non_openapi,
            Error::Config(ref msg)
                if msg.contains("rust")
                    && msg.contains("openapi_version")
                    && msg.contains("--version")
                    && !msg.contains("xidlc CLI")
        ),
        "unexpected error: {non_openapi:?}"
    );

    for plain in ["openapi", "open-rpc"] {
        let mock_on_plain = xidl_build::Builder::new()
            .with_lang(plain)
            .with_mock(true)
            .with_out_dir(&out_dir)
            .compile(&[&input])
            .expect_err("mock must be rejected for plain targets");
        assert!(
            matches!(mock_on_plain, Error::Config(ref msg) if msg.contains("--mock") && !msg.contains("xidlc CLI")),
            "unexpected error for '{plain}': {mock_on_plain:?}"
        );
    }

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

    for lang in ["rust", "rs", "axum", "ts-rest"] {
        let no_sides = xidl_build::Builder::new()
            .with_lang(lang)
            .with_client(false)
            .with_server(false)
            .with_out_dir(&out_dir)
            .compile(&[&input])
            .expect_err("client=false and server=false must fail");
        assert!(
            matches!(no_sides, Error::Config(ref msg) if msg.contains("client=false")),
            "unexpected error for '{lang}': {no_sides:?}"
        );
    }

    let version_conflict = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_api_version("v1")
        .with_api_versions("v1,v2")
        .with_out_dir(&out_dir)
        .compile(&[&input])
        .expect_err("setting both api_version and api_versions must fail");
    assert!(
        matches!(
            version_conflict,
            Error::Config(ref msg)
                if msg.contains("--api-version and --api-versions cannot be set together")
        ),
        "unexpected error: {version_conflict:?}"
    );

    let empty_inputs: [&str; 0] = [];
    let empty = xidl_build::Builder::new()
        .with_lang("rust")
        .with_out_dir(&out_dir)
        .compile(&empty_inputs)
        .expect_err("empty inputs must fail");
    assert!(
        matches!(empty, Error::Config(ref msg) if msg.contains("at least one input")),
        "unexpected error: {empty:?}"
    );

    let stdout_rename = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_out_dir("-")
        .with_output_filename("api.json")
        .compile(&[&input])
        .expect_err("with_output_filename with '-' out_dir must fail");
    assert!(
        matches!(stdout_rename, Error::Config(ref msg) if msg.contains("out_dir is '-'")),
        "unexpected error: {stdout_rename:?}"
    );

    let file_as_dir = scratch.path().join("not_a_dir");
    fs::write(&file_as_dir, "blocking file").expect("write blocking file");
    let io_failure = xidl_build::Builder::new()
        .with_lang("openapi")
        .with_out_dir(&file_as_dir)
        .compile(&[&input])
        .expect_err("existing regular file as out_dir must fail with Error::Io");
    assert!(
        matches!(io_failure, Error::Io(_)),
        "expected Error::Io, got: {io_failure:?}"
    );
}
