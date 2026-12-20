use std::collections::HashMap;
use xidlc::generate_from_source;

#[test]
fn unsupported_wire_behaviors_fail_before_rendering() {
    let targets: &[&str] = &[
        #[cfg(feature = "gen-rust")]
        "rust",
        #[cfg(feature = "gen-rust-jsonrpc")]
        "rust-jsonrpc",
        #[cfg(feature = "gen-rust-axum")]
        "rust-axum",
        #[cfg(feature = "gen-rust-axum-adapters")]
        "rust-axum-adapters",
        #[cfg(feature = "gen-typescript")]
        "typescript",
        #[cfg(feature = "gen-typescript-rest")]
        "typescript-rest",
        #[cfg(feature = "gen-typescript-rest-adapters")]
        "typescript-rest-adapters",
        #[cfg(feature = "gen-go")]
        "go",
        #[cfg(feature = "gen-go-rest")]
        "go-rest",
        #[cfg(feature = "gen-openrpc")]
        "openrpc",
    ];
    for &target in targets {
        for (source, annotation) in [
            (
                r#"struct Item { string id; };
               @discriminator("kind") union Rule switch(long) { case 1: Item item; };"#,
                "@discriminator",
            ),
            ("@final struct Rule { string id; };", "@final"),
            (
                "@extensibility(FINAL) struct Rule { string id; };",
                "@extensibility(FINAL)",
            ),
        ] {
            let error = generate_from_source(target, source, HashMap::new())
                .err()
                .expect("unsupported output must fail")
                .to_string();
            for hint in [target, "Rule", annotation] {
                assert!(error.contains(hint), "{target} {source}: {error}");
            }
        }
    }
}

#[test]
fn inspection_targets_preserve_both_wire_requirements() {
    let source = r#"
        @version enum V { v1, v2 };
        @final struct Item { string id; };
        @discriminator("kind") union Rule switch(long) { case 1: Item item; };
    "#;
    for target in ["typed-ast", "hir", "rest-hir", "jsonrpc-hir", "version-map"] {
        let files = generate_from_source(target, source, HashMap::new()).unwrap();
        assert!(!files.is_empty(), "{target}");
    }
}

#[cfg(feature = "gen-openrpc")]
#[test]
fn selected_version_checks_only_its_own_types() {
    let source = "@version enum V { v1, v2 }; struct Common { string id; }; @added(V::v2) @final struct Later { string name; };";
    let generate = |version: &str| {
        generate_from_source(
            "openrpc",
            source,
            HashMap::from([("api_version".into(), serde_json::json!(version))]),
        )
        .map_err(|error| error.to_string())
    };
    assert_eq!(generate("v1").unwrap().len(), 1);
    let error = generate("v2").err().expect("closed object");
    assert!(
        error.contains("v2") && error.contains("Later") && error.contains("@final"),
        "{error}"
    );
}

#[cfg(feature = "gen-openapi")]
#[test]
fn openapi_closes_only_the_projected_case_fields() {
    use serde_json::{Value, json};
    let source = r#"
        @version enum V { v1, v2 };
        @final struct Leaf { string id; };
        @final struct Item {
            @removed(V::v2) string old_value;
            @added(V::v2) Leaf nested;
        };
        @discriminator("type") union Rule switch(long) { case 1: Item item; };
    "#;
    for version in ["v1", "v2"] {
        let options = HashMap::from([("api_version".into(), json!(version))]);
        let files = generate_from_source("openapi", source, options).unwrap();
        assert_eq!(files.len(), 1);
        let doc: Value = serde_json::from_str(files[0].content()).unwrap();
        let root = "/components/schemas";
        let prefix = format!("{version}.");
        let schema = &doc.pointer(root).unwrap()[format!("{prefix}Rule")];
        assert!(schema.get("discriminator").is_none());
        let branch = &schema["oneOf"][0];
        assert_eq!(branch["properties"]["type"]["enum"], json!(["1"]));
        assert!(
            branch["required"]
                .as_array()
                .unwrap()
                .contains(&json!("type"))
        );
        assert_eq!(branch["unevaluatedProperties"], false);
        if version == "v1" {
            assert!(branch["properties"].get("nested").is_none());
            assert!(branch["properties"].get("old_value").is_some());
        } else {
            assert!(branch["properties"].get("old_value").is_none());
            assert_eq!(
                branch["properties"]["nested"]["$ref"],
                format!("#{root}/{prefix}Leaf")
            );
        }
    }
}

#[cfg(feature = "gen-rust")]
#[test]
fn unsupported_later_unit_leaves_an_empty_output_directory() {
    use std::fs;
    use xidlc::driver::{ArgsGenerate, Driver};

    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first.idl");
    let last = root.path().join("last.idl");
    let output = root.path().join("out");
    fs::write(&first, "struct First { string id; };").unwrap();
    fs::write(&last, "@final struct Last { string name; };").unwrap();
    let error = Driver::run(ArgsGenerate {
        lang: "rust".into(),
        out_dir: output.to_string_lossy().into(),
        files: vec![first, last],
        client: false,
        server: false,
        mock: false,
        dry_run: false,
        api_version: None,
        api_versions: None,
        openapi_version: None,
    })
    .unwrap_err();
    assert!(error.to_string().contains("Last"), "{error}");
    assert_eq!(fs::read_dir(output).expect("output directory").count(), 0);
}
