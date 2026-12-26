//! CLI-mode request validation that never needs a `xidlc` executable.
#![cfg(not(feature = "bundle"))]

use xidl_build::Error;

fn assert_config_err(result: Result<(), Error>, expected: &str) {
    match result.expect_err("invalid request must fail in CLI mode") {
        Error::Config(message) => {
            assert!(
                message.contains(expected),
                "expected '{expected}' in '{message}'"
            );
        }
        other => panic!("expected Error::Config, got {other:?}"),
    }
}

#[test]
fn rejects_client_and_server_disabled() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    for lang in ["rust", "rs", "axum", "ts-rest"] {
        assert_config_err(
            xidl_build::Builder::new()
                .with_lang(lang)
                .with_client(false)
                .with_server(false)
                .with_out_dir(&out_dir)
                .compile(&["api/city.idl"]),
            "client=false",
        );
    }
    assert!(!out_dir.exists(), "invalid config must not create out_dir");
}

#[test]
fn rejects_mock_for_plain_generator() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");
    for lang in ["openapi", "open-rpc", "mcp"] {
        assert_config_err(
            xidl_build::Builder::new()
                .with_lang(lang)
                .with_mock(true)
                .with_out_dir(&out_dir)
                .compile(&["api/city.idl"]),
            "--mock",
        );
    }
    assert!(!out_dir.exists(), "invalid config must not create out_dir");
}

#[test]
fn rejects_api_version_conflict_empty_inputs_and_unsupported_options() {
    let scratch = tempfile::tempdir().expect("create temp dir");
    let out_dir = scratch.path().join("out");

    assert_config_err(
        xidl_build::Builder::new()
            .with_lang("openapi")
            .with_api_version("v1")
            .with_api_versions("v1,v2")
            .with_out_dir(&out_dir)
            .compile(&["api/city.idl"]),
        "--api-version and --api-versions cannot be set together",
    );

    let empty: [&str; 0] = [];
    assert_config_err(
        xidl_build::Builder::new()
            .with_lang("rust")
            .with_out_dir(&out_dir)
            .compile(&empty),
        "at least one input",
    );

    for lang in ["axum", "mcp"] {
        assert_config_err(
            xidl_build::Builder::new()
                .with_lang(lang)
                .with_openapi_version("3.1")
                .with_out_dir(&out_dir)
                .compile(&["api/city.idl"]),
            "--version",
        );
    }

    for lang in ["rust", "rs"] {
        assert_config_err(
            xidl_build::Builder::new()
                .with_lang(lang)
                .with_output_filename("api.json")
                .with_out_dir(&out_dir)
                .compile(&["api/city.idl"]),
            "openapi/openrpc/mcp",
        );
    }

    assert_config_err(
        xidl_build::Builder::new()
            .with_lang("openapi")
            .with_output_filename("api.json")
            .with_out_dir("-")
            .compile(&["api/city.idl"]),
        "out_dir is '-'",
    );

    assert!(!out_dir.exists(), "invalid config must not create out_dir");
}
