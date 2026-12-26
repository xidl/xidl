//! Unit tests for CLI backend command construction and request validation.

use super::CliBackend;
use crate::error::Error;
use crate::spec::GenerateSpec;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

fn spec(lang: &str, client: bool, server: bool, mock: bool) -> GenerateSpec {
    GenerateSpec {
        lang: lang.to_string(),
        out_dir: PathBuf::from("/tmp/xidl-build-test-out"),
        client,
        server,
        mock,
        api_version: None,
        api_versions: None,
        target_options: BTreeMap::new(),
        inputs: vec![PathBuf::from("api/city.idl")],
    }
}

fn versioned_spec(
    lang: &str,
    api_version: Option<&str>,
    api_versions: Option<&str>,
) -> GenerateSpec {
    GenerateSpec {
        api_version: api_version.map(ToString::to_string),
        api_versions: api_versions.map(ToString::to_string),
        ..spec(lang, true, true, false)
    }
}

fn argv_of(command: &Command) -> Vec<String> {
    command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn assert_config_error(command: Result<Command, Error>, expected: &str) {
    match command.expect_err("request must be rejected before spawning xidlc") {
        Error::Config(message) => {
            assert!(message.contains(expected), "unexpected message: {message}");
        }
        other => panic!("expected Error::Config, got {other:?}"),
    }
}

#[test]
fn plain_generator_invocation_passes_no_flags() {
    let command = CliBackend::build_command(&spec("openapi", true, true, false))
        .expect("openapi request must build");
    assert_eq!(command.get_program().to_string_lossy(), "xidlc");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "openapi",
            "api/city.idl"
        ]
    );
}

#[test]
fn client_server_generator_passes_requested_flags() {
    let command = CliBackend::build_command(&spec("rust-axum", true, false, true))
        .expect("rust-axum request must build");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "rust-axum",
            "--client",
            "--mock",
            "api/city.idl"
        ]
    );
}

#[test]
fn client_server_generator_supports_server_only() {
    let command = CliBackend::build_command(&spec("rust-axum", false, true, false))
        .expect("server-only rust-axum request must build");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "rust-axum",
            "--server",
            "api/city.idl"
        ]
    );
}

#[test]
fn client_server_generator_passes_both_sides_in_order() {
    let command = CliBackend::build_command(&spec("rust-jsonrpc", true, true, false))
        .expect("rust-jsonrpc request must build");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "rust-jsonrpc",
            "--client",
            "--server",
            "api/city.idl"
        ]
    );
}

#[test]
fn language_aliases_are_canonicalized_and_forward_flags() {
    for (alias, canonical) in [
        ("axum", "rust-axum"),
        ("ts-rest", "typescript-rest"),
        ("rs", "rust"),
        ("golang", "go"),
        ("rs_jsonrpc", "rust-jsonrpc"),
    ] {
        let command = CliBackend::build_command(&spec(alias, true, false, true))
            .expect("client/server alias request must build");
        assert_eq!(
            argv_of(&command),
            vec![
                "gen",
                "--out-dir",
                "/tmp/xidl-build-test-out",
                canonical,
                "--client",
                "--mock",
                "api/city.idl"
            ],
            "unexpected argv for alias '{alias}'"
        );
    }

    let openrpc = CliBackend::build_command(&spec("open-rpc", true, true, false))
        .expect("open-rpc alias request must build");
    assert_eq!(
        argv_of(&openrpc),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "openrpc",
            "api/city.idl"
        ]
    );
}

#[test]
fn rejects_client_and_server_disabled_for_canonical_and_alias_targets() {
    for lang in ["rust", "rs", "axum", "ts-rest", "golang"] {
        assert_config_error(
            CliBackend::build_command(&spec(lang, false, false, false)),
            "client=false",
        );
    }
}

#[test]
fn rejects_mock_for_plain_generator_and_aliases() {
    for lang in ["openapi", "openrpc", "open-rpc", "mcp", "typed_ast"] {
        assert_config_error(
            CliBackend::build_command(&spec(lang, true, true, true)),
            "--mock",
        );
    }
}

#[test]
fn openapi_version_and_multiple_inputs_preserve_argument_order() {
    let spec = GenerateSpec {
        api_version: Some("v2".to_string()),
        target_options: BTreeMap::from([("openapi_version".to_string(), "3.1".to_string())]),
        inputs: vec![
            PathBuf::from("api/city.idl"),
            PathBuf::from("api/users.idl"),
        ],
        ..spec("openapi", true, true, false)
    };
    let command = CliBackend::build_command(&spec).expect("openapi request must build");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "--api-version",
            "v2",
            "openapi",
            "--version",
            "3.1",
            "api/city.idl",
            "api/users.idl"
        ]
    );
}

#[test]
fn rejects_openapi_version_for_other_generators() {
    let spec = GenerateSpec {
        target_options: BTreeMap::from([("openapi_version".to_string(), "3.1".to_string())]),
        ..spec("rust", true, true, false)
    };
    assert_config_error(CliBackend::build_command(&spec), "--version");
}

#[test]
fn rejects_unknown_target_options_empty_inputs_and_version_conflicts() {
    let unknown = GenerateSpec {
        target_options: BTreeMap::from([("unsupported".to_string(), "yes".to_string())]),
        ..spec("openapi", true, true, false)
    };
    assert_config_error(CliBackend::build_command(&unknown), "unsupported");

    let empty = GenerateSpec {
        inputs: Vec::new(),
        ..spec("rust", true, true, false)
    };
    assert_config_error(CliBackend::build_command(&empty), "at least one input");

    let conflict = versioned_spec("openapi", Some("v1"), Some("v1,v2"));
    assert_config_error(
        CliBackend::build_command(&conflict),
        "--api-version and --api-versions cannot be set together",
    );
}

#[test]
#[cfg(unix)]
fn failure_message_handles_stderr_stdout_fallback_and_empty_output() {
    use std::os::unix::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    let status = ExitStatus::from_raw(1 << 8);

    let both = CliBackend::failure_message(&Output {
        status,
        stdout: b"notice\n".to_vec(),
        stderr: b"  boom \n".to_vec(),
    });
    assert!(both.ends_with(":\nboom"), "unexpected message: {both}");
    assert!(!both.contains("notice"), "unexpected message: {both}");

    let stdout_only = CliBackend::failure_message(&Output {
        status,
        stdout: b"  stdout detail \n".to_vec(),
        stderr: b"   \n".to_vec(),
    });
    assert!(
        stdout_only.ends_with(":\nstdout detail"),
        "unexpected message: {stdout_only}"
    );

    let empty = CliBackend::failure_message(&Output {
        status,
        stdout: b" \n".to_vec(),
        stderr: Vec::new(),
    });
    assert!(!empty.contains('\n'), "unexpected trailing detail: {empty}");
    assert!(
        empty.contains("xidlc CLI failed with"),
        "unexpected message: {empty}"
    );
}

#[test]
fn api_version_selection_is_passed_before_the_language() {
    let command = CliBackend::build_command(&versioned_spec("openapi", Some("v1"), None))
        .expect("versioned request must build");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "--api-version",
            "v1",
            "openapi",
            "api/city.idl"
        ]
    );

    let command = CliBackend::build_command(&versioned_spec("openapi", None, Some("v1,v3")))
        .expect("versioned request must build");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "--api-versions",
            "v1,v3",
            "openapi",
            "api/city.idl"
        ]
    );
}
