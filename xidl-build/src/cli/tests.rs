//! Unit tests for CLI backend command construction and request validation.

use super::CliBackend;
use crate::error::Error;
use crate::spec::{DocumentOption, GenerateSpec};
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
        document: None,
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
fn client_server_generator_defaults_to_both_sides() {
    let command = CliBackend::build_command(&spec("rust-jsonrpc", true, true, false))
        .expect("rust-jsonrpc request must build");
    let argv = argv_of(&command);
    assert!(argv.contains(&"--client".to_string()));
    assert!(argv.contains(&"--server".to_string()));
    assert!(!argv.contains(&"--mock".to_string()));
}

#[test]
fn rejects_client_and_server_disabled() {
    assert_config_error(
        CliBackend::build_command(&spec("rust", false, false, false)),
        "client=false",
    );
}

#[test]
fn rejects_mock_for_plain_generator() {
    assert_config_error(
        CliBackend::build_command(&spec("openapi", true, true, true)),
        "--mock",
    );
}

#[test]
fn openapi_version_is_passed_after_the_language() {
    let spec = GenerateSpec {
        document: Some(DocumentOption::OpenApiVersion("3.1".to_string())),
        ..spec("openapi", true, true, false)
    };
    let command = CliBackend::build_command(&spec).expect("openapi request must build");
    assert_eq!(
        argv_of(&command),
        vec![
            "gen",
            "--out-dir",
            "/tmp/xidl-build-test-out",
            "openapi",
            "--version",
            "3.1",
            "api/city.idl"
        ]
    );
}

#[test]
fn schema_identifier_is_a_target_argument() {
    let template = "https://schemas.example.org/{version}";
    let mut request = GenerateSpec {
        document: Some(DocumentOption::JsonSchemaId(template.into())),
        ..versioned_spec("json-schema", Some("v1"), None)
    };
    let command = CliBackend::build_command(&request).unwrap();
    assert!(argv_of(&command).ends_with(&[
        "json-schema".into(),
        "--id".into(),
        template.into(),
        "api/city.idl".into(),
    ]));
    request.lang = "openapi".into();
    assert_config_error(CliBackend::build_command(&request), "--id");
}

#[test]
fn rejects_openapi_version_for_other_generators() {
    let spec = GenerateSpec {
        document: Some(DocumentOption::OpenApiVersion("3.1".to_string())),
        ..spec("rust", true, true, false)
    };
    assert_config_error(CliBackend::build_command(&spec), "--version");
}

#[test]
#[cfg(unix)]
fn failure_message_prefers_stderr_over_stdout() {
    let mut failing = Command::new("sh");
    failing
        .arg("-c")
        .arg("echo 'notice'; echo 'boom' >&2; exit 1");
    let output = failing.output().expect("failed to run helper shell");

    let message = CliBackend::failure_message(&output);
    assert!(message.contains("boom"), "unexpected message: {message}");
    assert!(!message.contains("notice"), "unexpected message: {message}");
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
