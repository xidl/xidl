//! Unit tests for target canonicalization and shared request validation.

use super::{GenerateSpec, OPENAPI_VERSION_OPTION};
use crate::error::Error;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn spec(lang: &str) -> GenerateSpec {
    GenerateSpec {
        lang: lang.to_string(),
        out_dir: PathBuf::from("/tmp/xidl-build-spec-test"),
        client: true,
        server: true,
        mock: false,
        api_version: None,
        api_versions: None,
        target_options: BTreeMap::new(),
        inputs: vec![PathBuf::from("api/city.idl")],
    }
}

fn assert_config_err(result: Result<(), Error>, expected: &str) {
    match result.expect_err("expected configuration error") {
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
fn canonicalize_lang_resolves_all_builtin_aliases() {
    let cases = [
        ("hir", "hir"),
        ("rest_hir", "rest-hir"),
        ("rest-hir", "rest-hir"),
        ("jsonrpc_hir", "jsonrpc-hir"),
        ("jsonrpc-hir", "jsonrpc-hir"),
        ("typed_ast", "typed-ast"),
        ("typed-ast", "typed-ast"),
        ("rs", "rust"),
        ("rust", "rust"),
        ("rust_jsonrpc", "rust-jsonrpc"),
        ("rust-jsonrpc", "rust-jsonrpc"),
        ("rs_jsonrpc", "rust-jsonrpc"),
        ("rs-jsonrpc", "rust-jsonrpc"),
        ("axum", "rust-axum"),
        ("rust_axum", "rust-axum"),
        ("rust-axum", "rust-axum"),
        ("rs_axum", "rust-axum"),
        ("rs-axum", "rust-axum"),
        ("ts", "typescript"),
        ("typescript", "typescript"),
        ("ts_jsonrpc", "typescript-jsonrpc"),
        ("ts-jsonrpc", "typescript-jsonrpc"),
        ("typescript_jsonrpc", "typescript-jsonrpc"),
        ("typescript-jsonrpc", "typescript-jsonrpc"),
        ("ts_rest", "typescript-rest"),
        ("ts-rest", "typescript-rest"),
        ("typescript_rest", "typescript-rest"),
        ("typescript-rest", "typescript-rest"),
        ("go", "go"),
        ("golang", "go"),
        ("go_rest", "go-rest"),
        ("go-rest", "go-rest"),
        ("go_jsonrpc", "go-jsonrpc"),
        ("go-jsonrpc", "go-jsonrpc"),
        ("golang_jsonrpc", "go-jsonrpc"),
        ("golang-jsonrpc", "go-jsonrpc"),
        ("openapi", "openapi"),
        ("openrpc", "openrpc"),
        ("open-rpc", "openrpc"),
        ("mcp", "mcp"),
        ("version_map", "version-map"),
        ("version-map", "version-map"),
        ("http-docs", "http-docs"),
        ("RUST", "RUST"),
        ("", ""),
    ];
    for (raw, expected) in cases {
        assert_eq!(GenerateSpec::canonicalize_lang(raw), expected, "for {raw}");
    }
}

#[cfg(feature = "bundle")]
#[test]
fn canonicalize_lang_matches_xidlc_plugin_for_every_builtin_target_and_alias() {
    use xidlc::targets::Plugin;

    let samples = [
        "hir",
        "rest_hir",
        "rest-hir",
        "jsonrpc_hir",
        "jsonrpc-hir",
        "typed_ast",
        "typed-ast",
        "rs",
        "rust",
        "rust_jsonrpc",
        "rust-jsonrpc",
        "rs_jsonrpc",
        "rs-jsonrpc",
        "axum",
        "rust_axum",
        "rust-axum",
        "rs_axum",
        "rs-axum",
        "ts",
        "typescript",
        "ts_jsonrpc",
        "ts-jsonrpc",
        "typescript_jsonrpc",
        "typescript-jsonrpc",
        "ts_rest",
        "ts-rest",
        "typescript_rest",
        "typescript-rest",
        "go",
        "golang",
        "go_rest",
        "go-rest",
        "go_jsonrpc",
        "go-jsonrpc",
        "golang_jsonrpc",
        "golang-jsonrpc",
        "openapi",
        "openrpc",
        "open-rpc",
        "mcp",
        "version_map",
        "version-map",
        "rust-axum-adapters",
        "custom_plugin",
        "RUST",
        "Axum",
        " rust ",
        "",
    ];

    for raw in samples {
        let plugin = Plugin::from_name(raw);
        // Exhaustive match forces this parity check to update if xidlc adds a Plugin variant.
        let expected = match &plugin {
            Plugin::Hir
            | Plugin::RestHir
            | Plugin::JsonRpcHir
            | Plugin::TypedAst
            | Plugin::Rust
            | Plugin::RustJsonRpc
            | Plugin::Axum
            | Plugin::Typescript
            | Plugin::TypescriptJsonRpc
            | Plugin::TypescriptRest
            | Plugin::Go
            | Plugin::GoRest
            | Plugin::GoJsonRpc
            | Plugin::Openapi
            | Plugin::Openrpc
            | Plugin::Mcp
            | Plugin::VersionMap
            | Plugin::Custom(_) => plugin.canonical_name(),
        };
        assert_eq!(
            GenerateSpec::canonicalize_lang(raw),
            expected,
            "xidl-build canonicalization drifted from xidlc::targets::Plugin for '{raw}'"
        );
    }
}

#[test]
fn client_server_aliases_enforce_sides_and_allow_mock() {
    for alias in [
        "rs",
        "rs-jsonrpc",
        "rust_jsonrpc",
        "axum",
        "rs_axum",
        "ts",
        "ts-jsonrpc",
        "typescript_jsonrpc",
        "ts-rest",
        "typescript_rest",
        "golang",
        "go_rest",
        "go_jsonrpc",
        "golang-jsonrpc",
    ] {
        for (client, server) in [(true, true), (true, false), (false, true)] {
            let mut sided = spec(alias);
            sided.client = client;
            sided.server = server;
            sided.mock = true;
            assert!(
                sided.validate().is_ok(),
                "alias '{alias}' must accept client={client}, server={server}, mock=true"
            );
        }

        let mut no_sides = spec(alias);
        no_sides.client = false;
        no_sides.server = false;
        assert_config_err(no_sides.validate(), "client=false");
    }
}

#[test]
fn plain_aliases_ignore_sides_and_reject_mock_with_backend_neutral_message() {
    for alias in [
        "openapi",
        "open-rpc",
        "mcp",
        "typed_ast",
        "version_map",
        "custom",
    ] {
        let mut no_sides = spec(alias);
        no_sides.client = false;
        no_sides.server = false;
        assert!(
            no_sides.validate().is_ok(),
            "plain alias '{alias}' must ignore client/server toggles"
        );

        let mut req = spec(alias);
        req.mock = true;
        let err = req.validate().expect_err("plain target must reject --mock");
        match err {
            Error::Config(message) => {
                assert!(message.contains("--mock"), "unexpected message: {message}");
                assert!(
                    !message.contains("xidlc CLI"),
                    "error message must be backend-neutral: {message}"
                );
            }
            other => panic!("expected Error::Config, got {other:?}"),
        }
    }
}

#[test]
fn validate_rejects_empty_inputs_version_conflict_and_unknown_options() {
    let mut empty = spec("rust");
    empty.inputs.clear();
    assert_config_err(empty.validate(), "at least one input");

    let mut conflict = spec("openapi");
    conflict.api_version = Some("v1".to_string());
    conflict.api_versions = Some("v1,v2".to_string());
    assert_config_err(
        conflict.validate(),
        "--api-version and --api-versions cannot be set together",
    );

    let mut unknown = spec("openapi");
    unknown
        .target_options
        .insert("unknown_flag".to_string(), "1".to_string());
    assert_config_err(unknown.validate(), "unknown_flag");

    let mut wrong_target = spec("axum");
    wrong_target
        .target_options
        .insert(OPENAPI_VERSION_OPTION.to_string(), "3.1".to_string());
    let err = wrong_target
        .validate()
        .expect_err("non-openapi target must reject openapi_version");
    match err {
        Error::Config(message) => {
            assert!(
                message.contains("rust-axum")
                    && message.contains("openapi_version")
                    && message.contains("--version"),
                "unexpected message: {message}"
            );
            assert!(
                !message.contains("xidlc CLI"),
                "error message must be backend-neutral: {message}"
            );
        }
        other => panic!("expected Error::Config, got {other:?}"),
    }
}
