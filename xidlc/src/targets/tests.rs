use super::*;

#[test]
fn test_plugin_from_str() {
    let cases = [
        ("hir", Plugin::Hir),
        ("rest_hir", Plugin::RestHir),
        ("rest-hir", Plugin::RestHir),
        ("jsonrpc_hir", Plugin::JsonRpcHir),
        ("jsonrpc-hir", Plugin::JsonRpcHir),
        ("typed_ast", Plugin::TypedAst),
        ("typed-ast", Plugin::TypedAst),
        ("rs", Plugin::Rust),
        ("rust", Plugin::Rust),
        ("rust_jsonrpc", Plugin::RustJsonRpc),
        ("rust-jsonrpc", Plugin::RustJsonRpc),
        ("rs_jsonrpc", Plugin::RustJsonRpc),
        ("rs-jsonrpc", Plugin::RustJsonRpc),
        ("axum", Plugin::Axum),
        ("rust_axum", Plugin::Axum),
        ("rust-axum", Plugin::Axum),
        ("rs_axum", Plugin::Axum),
        ("rs-axum", Plugin::Axum),
        ("ts", Plugin::Typescript),
        ("typescript", Plugin::Typescript),
        ("ts_jsonrpc", Plugin::TypescriptJsonRpc),
        ("ts-jsonrpc", Plugin::TypescriptJsonRpc),
        ("typescript_jsonrpc", Plugin::TypescriptJsonRpc),
        ("typescript-jsonrpc", Plugin::TypescriptJsonRpc),
        ("ts_rest", Plugin::TypescriptRest),
        ("ts-rest", Plugin::TypescriptRest),
        ("typescript_rest", Plugin::TypescriptRest),
        ("typescript-rest", Plugin::TypescriptRest),
        ("go", Plugin::Go),
        ("golang", Plugin::Go),
        ("go_rest", Plugin::GoRest),
        ("go-rest", Plugin::GoRest),
        ("go_jsonrpc", Plugin::GoJsonRpc),
        ("go-jsonrpc", Plugin::GoJsonRpc),
        ("golang_jsonrpc", Plugin::GoJsonRpc),
        ("golang-jsonrpc", Plugin::GoJsonRpc),
        ("openapi", Plugin::Openapi),
        ("openrpc", Plugin::Openrpc),
        ("open-rpc", Plugin::Openrpc),
        ("mcp", Plugin::Mcp),
        ("version_map", Plugin::VersionMap),
        ("version-map", Plugin::VersionMap),
        (
            "rust-axum-adapters",
            Plugin::Custom("rust-axum-adapters".into()),
        ),
        (
            "rust_axum_adapters",
            Plugin::Custom("rust_axum_adapters".into()),
        ),
        (
            "typescript-rest-adapters",
            Plugin::Custom("typescript-rest-adapters".into()),
        ),
        (
            "ts-rest-adapters",
            Plugin::Custom("ts-rest-adapters".into()),
        ),
        ("custom_plugin", Plugin::Custom("custom_plugin".into())),
    ];

    for (input, expected) in cases {
        let plugin = Plugin::from(input);
        assert_eq!(plugin, expected);
        assert_eq!(plugin.is_builtin(), !matches!(expected, Plugin::Custom(_)));
    }

    let custom = Plugin::from("rust-axum-adapters");
    assert!(!custom.is_builtin());
    assert_eq!(custom.canonical_name(), "rust-axum-adapters");
    assert_eq!(custom.cache_key(), "rust-axum-adapters");
    assert_eq!(custom.default_client_server(), (false, true));
}

#[test]
fn canonical_names_and_defaults_cover_all_builtin_targets() {
    let expected = [
        (Plugin::Hir, "hir", (false, true)),
        (Plugin::RestHir, "rest-hir", (false, true)),
        (Plugin::JsonRpcHir, "jsonrpc-hir", (false, true)),
        (Plugin::TypedAst, "typed-ast", (false, true)),
        (Plugin::Rust, "rust", (false, true)),
        (Plugin::RustJsonRpc, "rust-jsonrpc", (false, true)),
        (Plugin::Axum, "rust-axum", (false, true)),
        (Plugin::Typescript, "typescript", (false, true)),
        (
            Plugin::TypescriptJsonRpc,
            "typescript-jsonrpc",
            (true, true),
        ),
        (Plugin::TypescriptRest, "typescript-rest", (true, false)),
        (Plugin::Go, "go", (false, true)),
        (Plugin::GoRest, "go-rest", (false, true)),
        (Plugin::GoJsonRpc, "go-jsonrpc", (true, true)),
        (Plugin::Openapi, "openapi", (false, true)),
        (Plugin::Openrpc, "openrpc", (false, true)),
        (Plugin::Mcp, "mcp", (false, true)),
        (Plugin::VersionMap, "version-map", (false, true)),
    ];

    for (plugin, name, roles) in expected {
        assert!(plugin.is_builtin());
        assert_eq!(plugin.canonical_name(), name);
        assert_eq!(plugin.cache_key(), name);
        assert_eq!(plugin.default_client_server(), roles);
        assert_eq!(Plugin::from_name(name), plugin);
    }
}

#[test]
fn plugin_from_name_preserves_unmatched_and_boundary_inputs_as_custom() {
    for raw in ["", "RUST", "Axum", " rust "] {
        let plugin = Plugin::from_name(raw);
        assert_eq!(plugin, Plugin::Custom(raw.to_owned()));
        assert!(!plugin.is_builtin());
        assert_eq!(plugin.canonical_name(), raw);
        assert_eq!(plugin.cache_key(), raw);
    }
}

#[test]
fn template_properties_sanitize_strips_only_internal_keys() {
    let props = std::collections::HashMap::from([
        (IDL_PROPERTY.to_string(), serde_json::json!("struct A {};")),
        (TARGET_LANG_PROPERTY.to_string(), serde_json::json!("rust")),
        (
            MOUNT_PROPERTY.to_string(),
            serde_json::json!({"dep": "/tmp"}),
        ),
        (
            ENABLE_METADATA_PROPERTY.to_string(),
            serde_json::json!(true),
        ),
        (
            XIDLC_VERSION_PROPERTY.to_string(),
            serde_json::json!("1.0.0"),
        ),
    ]);
    let sanitized = TemplateProperties::sanitize(&props);
    assert!(!sanitized.contains_key(IDL_PROPERTY));
    assert!(!sanitized.contains_key(TARGET_LANG_PROPERTY));
    assert!(!sanitized.contains_key(MOUNT_PROPERTY));
    assert_eq!(
        sanitized.get(ENABLE_METADATA_PROPERTY),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        sanitized.get(XIDLC_VERSION_PROPERTY),
        Some(&serde_json::json!("1.0.0"))
    );
}
