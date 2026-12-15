#![cfg(all(
    feature = "gen-openapi",
    feature = "gen-typescript-rest",
    feature = "gen-go-rest",
    feature = "gen-rust-axum"
))]

use std::{collections::HashMap, path::Path};

const CONTRACT: &str = r#"
    struct Widget { string id; };
    interface Widgets {
        @post(path="/widgets") @http(201) Widget create();
        @post(path="/jobs") @http(status=202) void enqueue();
        @get(path="/events") @server_stream @http(202) string events();
    };
"#;

fn generate(target: &str) -> String {
    xidlc::driver::Generator::new(target.into())
        .generate_from_idl(
            CONTRACT,
            Path::new("widgets.idl"),
            HashMap::from([("enable_server".into(), true.into())]),
        )
        .unwrap()
        .iter()
        .map(|file| file.content())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn publishes_created_and_accepted_with_the_declared_bodies() {
    let doc: serde_json::Value = serde_json::from_str(&generate("openapi")).unwrap();
    for (path, method, code, reason, body) in [
        ("/widgets", "post", "201", "Created", true),
        ("/jobs", "post", "202", "Accepted", false),
        ("/events", "get", "202", "Accepted", true),
    ] {
        let responses = &doc["paths"][path][method]["responses"];
        let success = &responses[code];
        assert_eq!(success["description"], reason);
        assert_eq!(success.get("content").is_some(), body);
        assert!(responses.get("200").is_none());
    }
}

#[test]
fn emits_declared_success_in_all_server_targets() {
    for (target, created, accepted) in [
        ("rust-axum", "from_u16(201)", "from_u16(202)"),
        ("typescript-rest", "status:201", "status:202"),
        ("go-rest", "c.Status(201)", "c.Status(202)"),
    ] {
        let output = generate(target)
            .split_whitespace()
            .collect::<String>()
            .replace(",)", ")");
        assert!(output.contains(created), "{target}: missing {created}");
        assert_eq!(
            output.matches(accepted).count(),
            2,
            "{target}: both the empty and streaming operations must return 202"
        );
    }
}

#[cfg(feature = "cli")]
#[test]
fn http_lint_validates_operation_status() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("widgets.idl");
    for (source, expected) in [
        (CONTRACT.to_string(), true),
        (CONTRACT.replace("@http(201)", "@http(400)"), false),
    ] {
        std::fs::write(&file, source).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_xidlc"))
            .args(["lint", "--protocol", "http"])
            .arg(&file)
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            expected,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if !expected {
            assert!(String::from_utf8_lossy(&output.stderr).contains("200..=299"));
        }
    }
}
