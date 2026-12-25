use super::super::*;
use xidl_parser::diagnostic::DiagnosticCode;

#[test]
fn plugin_mode_handles_builtin_errors_hir_kinds_and_missing_inputs() {
    for (protocol, expected) in [
        (None, "rpc"),
        (Some(HirProjectionKind::Rpc), "rpc"),
        (Some(HirProjectionKind::Http), "http"),
        (Some(HirProjectionKind::JsonRpc), "jsonrpc"),
    ] {
        let options = LintOptions {
            protocol,
            ..Default::default()
        };
        assert_eq!(options.hir_kind(), expected);
    }

    let dir = tempfile::tempdir().expect("temp dir");
    let bad = dir.path().join("bad.idl");
    let broken = dir.path().join("broken.idl");
    let clean = dir.path().join("clean.idl");
    std::fs::write(&bad, "struct Bad { sequence<long, 0> values; };\n").expect("write bad");
    std::fs::write(&broken, "struct Broken {").expect("write broken");
    std::fs::write(&clean, "struct Ok { string name; };\n").expect("write clean");

    let skipped = LintDriver::new(LintOptions {
        plugins: vec!["never-spawned-plugin".into()],
        files: vec![bad],
        ..Default::default()
    })
    .run()
    .expect("built-in semantic error skips plugins");
    assert!(skipped.failed());
    assert!(skipped.findings().iter().any(|finding| matches!(
        finding,
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::SemanticError
    )));

    let syntax = LintDriver::new(LintOptions {
        plugins: vec!["never-spawned-plugin".into()],
        files: vec![broken],
        ..Default::default()
    })
    .run()
    .expect("graph syntax error skips plugins");
    assert!(syntax.failed());
    assert!(syntax.findings().iter().any(|finding| matches!(
        finding,
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::SyntaxError
    )));

    let missing_plugin = LintDriver::new(LintOptions {
        plugins: vec!["missing-xidl-lint-fixture".into()],
        files: vec![clean],
        ..Default::default()
    })
    .run()
    .expect_err("missing plugin must return rpc error");
    assert!(
        matches!(
            &missing_plugin,
            IdlcError::Rpc(msg) if msg.contains("cannot find plugin: missing-xidl-lint-fixture")
        ),
        "{missing_plugin:?}"
    );

    let missing_file = LintDriver::new(LintOptions {
        plugins: vec!["never-spawned-plugin".into()],
        files: vec![dir.path().join("nope.idl")],
        ..Default::default()
    })
    .run()
    .expect_err("missing input in plugin mode propagates import error");
    assert!(
        matches!(
            &missing_file,
            IdlcError::Import(ImportError::Io { path, source })
                if path.ends_with("nope.idl")
                    && source.kind() == std::io::ErrorKind::NotFound
        ),
        "{missing_file:?}"
    );
}

fn compile_lint_fixture(directory: &Path) -> PathBuf {
    let source = directory.join("lint_fixture.rs");
    std::fs::write(
        &source,
        r##"use std::io::{self, BufRead, Write};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        let id = if line.contains("\"id\":1") { "1" } else { "2" };
        let res = if line.contains("\"get_engine_version\"") {
            r#""*""#
        } else {
            r#"[{"unit_id":"api","code":"warn-mapped","severity":"warning","message":"mapped"},{"unit_id":"external","code":"warn-unmapped","severity":"warning","message":"unmapped"}]"#
        };
        println!("{{\"id\":{id},\"result\":{res}}}");
        io::stdout().flush()?;
    }
    Ok(())
}
"##,
    )
    .expect("write lint fixture source");
    let executable = directory.join(format!("lint-fixture{}", std::env::consts::EXE_SUFFIX));
    let built =
        std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg("--edition=2024")
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("compile lint fixture");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    executable
}

#[test]
fn plugin_mode_maps_unit_sources_streams_findings_and_enforces_deny_warnings() {
    let dir = tempfile::tempdir().expect("temp dir");
    let executable = compile_lint_fixture(dir.path());
    let source = "struct Ok { string name; };\n";
    std::fs::write(dir.path().join("api.idl"), source).expect("write api.idl");
    let exe_name = executable
        .file_name()
        .and_then(|name| name.to_str())
        .expect("fixture file name");
    let manifest = dir.path().join("xidl.toml");
    std::fs::write(
        &manifest,
        format!(
            "name = \"demo\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n\n\
             [plugins]\nlint-fixture = {{ path = \"{exe_name}\" }}\n"
        ),
    )
    .expect("write manifest");

    let mut seen_codes = Vec::new();
    let allow_warn = LintDriver::new(LintOptions {
        deny_warnings: false,
        plugins: vec!["lint-fixture".into()],
        files: vec![manifest.clone()],
        ..Default::default()
    })
    .run_with_reporter(|finding: &LintFinding| {
        if let LintFinding::Plugin { diagnostic, .. } = finding {
            seen_codes.push(diagnostic.code.clone());
        }
    })
    .expect("run plugin lint without deny_warnings");
    assert!(!allow_warn.failed());
    assert_eq!(seen_codes, vec!["warn-mapped", "warn-unmapped"]);
    assert!(matches!(
        &allow_warn.findings()[0],
        LintFinding::Plugin { filename, source: mapped, diagnostic }
            if filename.ends_with("api.idl")
                && mapped == source
                && diagnostic.severity == Severity::Warning
    ));
    assert!(matches!(
        &allow_warn.findings()[1],
        LintFinding::Plugin { filename, source: unmapped, .. }
            if filename == "external" && unmapped.is_empty()
    ));

    let deny_warn = LintDriver::new(LintOptions {
        deny_warnings: true,
        plugins: vec!["lint-fixture".into()],
        files: vec![manifest],
        ..Default::default()
    })
    .run()
    .expect("run plugin lint with deny_warnings");
    assert!(deny_warn.failed());
    assert!(matches!(
        deny_warn.into_result(),
        Err(IdlcError::LintFailed)
    ));
}
