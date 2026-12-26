//! `[[generate]]` manifest parsing and validation.

use super::{invalid_field, parse, parse_err};
use crate::library::ManifestError;
use std::collections::BTreeMap;

#[test]
fn parses_generate_targets_with_all_fields() {
    let manifest = parse(
        r#"
name = "billing"
version = "1.0.0"

[[generate]]
target = "  rust-axum  "
out_dir = "  gen/rust  "
server = true
client = true
mock = true
api_version = " v1 "

[[generate]]
target = "openapi"
out_dir = "gen/openapi"
api_versions = " * "
options = { openapi_version = "3.1", custom = "" }
"#,
    );

    assert_eq!(manifest.generate().len(), 2);

    let rust = &manifest.generate()[0];
    assert_eq!(rust.target(), "rust-axum");
    assert_eq!(rust.out_dir(), "gen/rust");
    assert_eq!(rust.client(), Some(true));
    assert_eq!(rust.server(), Some(true));
    assert_eq!(rust.resolved_client_server(), (true, true));
    assert!(rust.mock());
    assert_eq!(rust.api_version(), Some("v1"));
    assert_eq!(rust.api_versions(), None);
    assert!(rust.options().is_empty());

    let openapi = &manifest.generate()[1];
    assert_eq!(openapi.target(), "openapi");
    assert_eq!(openapi.out_dir(), "gen/openapi");
    assert_eq!(openapi.client(), None);
    assert_eq!(openapi.server(), None);
    assert_eq!(openapi.resolved_client_server(), (false, true));
    assert!(!openapi.mock());
    assert_eq!(openapi.api_version(), None);
    assert_eq!(openapi.api_versions(), Some("*"));
    assert_eq!(
        openapi.options(),
        &BTreeMap::from([
            ("custom".to_string(), String::new()),
            ("openapi_version".to_string(), "3.1".to_string()),
        ])
    );
}

#[test]
fn resolves_client_server_defaults_and_partial_overrides() {
    let manifest = parse(
        r#"
name = "billing"
version = "1.0.0"

[[generate]]
target = "rust-axum"
out_dir = "gen/rust"

[[generate]]
target = "ts-rest"
out_dir = "gen/ts"

[[generate]]
target = "ts-rest"
out_dir = "gen/ts-server"
server = true

[[generate]]
target = "ts-rest"
out_dir = "gen/ts-none"
client = false

[[generate]]
target = "rust-axum"
out_dir = "gen/rust-client"
client = true

[[generate]]
target = "rust-axum"
out_dir = "gen/rust-none"
server = false

[[generate]]
target = "custom-plugin"
out_dir = "gen/custom"
"#,
    );

    let pairs = manifest
        .generate()
        .iter()
        .map(|entry| (entry.out_dir(), entry.resolved_client_server()))
        .collect::<Vec<_>>();
    assert_eq!(
        pairs,
        vec![
            ("gen/rust", (false, true)),
            ("gen/ts", (true, false)),
            ("gen/ts-server", (false, true)),
            ("gen/ts-none", (false, false)),
            ("gen/rust-client", (true, false)),
            ("gen/rust-none", (false, false)),
            ("gen/custom", (false, true)),
        ]
    );
}

#[test]
fn rejects_invalid_generate_target_fields() {
    let cases = [
        (
            "[[generate]]\ntarget = \"   \"\nout_dir = \"gen/rust\"\n",
            "generate[0].target",
            "must not be empty",
        ),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"\"\n",
            "generate[0].out_dir",
            "must not be empty",
        ),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\napi_version = \"  \"\n",
            "generate[0].api_version",
            "must not be empty",
        ),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\napi_versions = \"\"\n",
            "generate[0].api_versions",
            "must not be empty",
        ),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\n\
             api_version = \"v1\"\napi_versions = \"*\"\n",
            "generate[0]",
            "both `api_version` and `api_versions`",
        ),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\n\
             options = { \"\" = \"value\" }\n",
            "generate[0].options",
            "option key must not be empty",
        ),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\n\
             options = { \"   \" = \"value\" }\n",
            "generate[0].options",
            "option key must not be empty",
        ),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\n\n\
             [[generate]]\ntarget = \" \"\nout_dir = \"gen/ts\"\n",
            "generate[1].target",
            "must not be empty",
        ),
    ];

    for (section, field, reason) in cases {
        let error = parse_err(&format!(
            "name = \"billing\"\nversion = \"1.0.0\"\n\n{section}"
        ));
        assert_eq!(invalid_field(&error), field, "{error}");
        assert!(error.to_string().contains(reason), "{error}");
    }
}

#[test]
fn rejects_missing_required_or_unknown_generate_fields() {
    for (section, needle) in [
        ("[[generate]]\nout_dir = \"gen/rust\"\n", "target"),
        ("[[generate]]\ntarget = \"rust\"\n", "out_dir"),
        (
            "[[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\nextra = true\n",
            "extra",
        ),
    ] {
        let error = parse_err(&format!(
            "name = \"billing\"\nversion = \"1.0.0\"\n\n{section}"
        ));
        assert!(
            matches!(error, ManifestError::Deserialize { .. }),
            "{error}"
        );
        assert!(error.to_string().contains(needle), "{error}");
    }
}
