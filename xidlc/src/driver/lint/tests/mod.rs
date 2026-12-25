mod plugins;

use super::*;
use xidl_parser::diagnostic::DiagnosticCode;

#[test]
fn fragment_lint_reports_annotations_and_syntax_errors() {
    let clean =
        LintDriver::lint_fragment("struct Item { string name; };\n").expect("lint clean fragment");
    assert!(clean.is_empty());

    let misspelled = LintDriver::lint_fragment("struct Item { @optinal string extra; };\n")
        .expect("lint misspelled annotation");
    assert_eq!(misspelled.as_slice().len(), 1);
    let finding = &misspelled.as_slice()[0];
    assert_eq!(finding.code, DiagnosticCode::MisspelledAnnotation);
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(finding.suggestion.as_deref(), Some("optional"));

    let unknown = LintDriver::lint_fragment("@doc(\"Custom\") struct Item { string name; };\n")
        .expect("lint unknown annotation");
    assert_eq!(unknown.as_slice().len(), 1);
    assert_eq!(
        unknown.as_slice()[0].code,
        DiagnosticCode::UnknownAnnotation
    );
    assert_eq!(unknown.as_slice()[0].severity, Severity::Warning);

    let broken = LintDriver::lint_fragment("struct Broken {").expect("lint syntax error");
    assert!(broken.has_errors());
    assert!(
        broken
            .as_slice()
            .iter()
            .any(|item| item.code == DiagnosticCode::SyntaxError)
    );
}

#[test]
fn deny_warnings_controls_failure_for_compiler_findings() {
    let dir = tempfile::tempdir().expect("temp dir");
    let clean_path = dir.path().join("clean.idl");
    let warn_path = dir.path().join("warn.idl");
    std::fs::write(&clean_path, "struct Account { string id; };\n").expect("write clean");
    std::fs::write(
        &warn_path,
        "@doc(\"Custom metadata\") struct Account { string id; };\n",
    )
    .expect("write warn");

    let clean_outcome = LintDriver::new(LintOptions {
        deny_warnings: true,
        files: vec![clean_path],
        ..Default::default()
    })
    .run()
    .expect("run clean lint");
    assert!(!clean_outcome.failed());
    assert!(clean_outcome.findings().is_empty());
    assert!(clean_outcome.into_result().is_ok());

    let allow_warn = LintDriver::new(LintOptions {
        deny_warnings: false,
        files: vec![warn_path.clone()],
        ..Default::default()
    })
    .run()
    .expect("run warning lint without deny");
    assert!(!allow_warn.failed());
    assert_eq!(allow_warn.findings().len(), 1);
    assert!(matches!(
        &allow_warn.findings()[0],
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::UnknownAnnotation
                && diagnostic.severity == Severity::Warning
    ));
    assert!(allow_warn.into_result().is_ok());

    let deny_warn = LintDriver::new(LintOptions {
        deny_warnings: true,
        files: vec![warn_path],
        ..Default::default()
    })
    .run()
    .expect("run warning lint with deny");
    assert!(deny_warn.failed());
    assert_eq!(deny_warn.findings().len(), 1);
    assert!(matches!(
        deny_warn.into_result(),
        Err(IdlcError::LintFailed)
    ));
}

#[test]
fn full_lint_runs_semantic_and_protocol_passes_while_fragment_skips_them() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bad_seq = dir.path().join("bad_seq.idl");
    std::fs::write(&bad_seq, "struct Bad { sequence<long, 0> values; };\n").expect("write bad seq");

    let fragment = LintDriver::new(LintOptions {
        files: vec![bad_seq.clone()],
        ..Default::default()
    })
    .run()
    .expect("run fragment lint");
    assert!(!fragment.failed());
    assert!(fragment.findings().is_empty());

    let full = LintDriver::new(LintOptions {
        full: true,
        files: vec![bad_seq],
        ..Default::default()
    })
    .run()
    .expect("run full lint");
    assert!(full.failed());
    assert!(full.findings().iter().any(|finding| matches!(
        finding,
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::SemanticError
    )));

    let http_ok = dir.path().join("http_ok.idl");
    let http_bad = dir.path().join("http_bad.idl");
    let template = "\
        struct Widget { string id; };\n\
        interface Widgets {\n\
            @post(path=\"/widgets\") @http(STATUS) Widget create();\n\
        };\n";
    std::fs::write(&http_ok, template.replace("STATUS", "201")).expect("write http ok");
    std::fs::write(&http_bad, template.replace("STATUS", "400")).expect("write http bad");

    let ok_outcome = LintDriver::new(LintOptions {
        protocol: Some(HirProjectionKind::Http),
        files: vec![http_ok],
        ..Default::default()
    })
    .run()
    .expect("run valid http lint");
    assert!(!ok_outcome.failed());
    assert!(ok_outcome.findings().is_empty());

    let bad_outcome = LintDriver::new(LintOptions {
        protocol: Some(HirProjectionKind::Http),
        files: vec![http_bad],
        ..Default::default()
    })
    .run()
    .expect("run invalid http lint");
    assert!(bad_outcome.failed());
    assert!(bad_outcome.findings().iter().any(|finding| matches!(
        finding,
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::ProtocolError
                && diagnostic.message.contains("200..=299")
    )));
}

#[test]
fn lint_handles_missing_files_invalid_imports_and_graph_syntax_errors() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("missing.idl");
    let warn = dir.path().join("warn.idl");
    let broken = dir.path().join("broken.idl");
    let bad_import = dir.path().join("bad_import.idl");
    std::fs::write(&warn, "@doc(\"Note\") struct Item { string id; };\n").expect("write warn");
    std::fs::write(&broken, "struct Broken {").expect("write broken");
    std::fs::write(
        &bad_import,
        "import \"does_not_exist.idl\";\nstruct Item { long x; };\n",
    )
    .expect("write bad import");

    let mut streamed = Vec::new();
    let multi = LintDriver::new(LintOptions {
        files: vec![missing, warn],
        ..Default::default()
    })
    .run_with_reporter(|finding: &LintFinding| match finding {
        LintFinding::Compiler { .. } => streamed.push("compiler"),
        LintFinding::Plugin { .. } => streamed.push("plugin"),
        LintFinding::FileError { .. } => streamed.push("file-error"),
    })
    .expect("run multi-file lint");
    assert!(multi.failed());
    assert_eq!(streamed, vec!["file-error", "compiler"]);
    assert!(matches!(
        &multi.findings()[0],
        LintFinding::FileError { filename, error: IdlcError::Io(_) }
            if filename.ends_with("missing.idl")
    ));
    assert!(matches!(
        &multi.findings()[1],
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::UnknownAnnotation
    ));

    let syntax = LintDriver::new(LintOptions {
        full: true,
        files: vec![broken],
        ..Default::default()
    })
    .run()
    .expect("run full lint on syntax error");
    assert!(syntax.failed());
    assert!(!syntax.findings().is_empty());
    assert!(
        syntax
            .findings()
            .iter()
            .all(|finding| matches!(finding, LintFinding::Compiler { .. }))
    );
    assert!(syntax.findings().iter().any(|finding| matches!(
        finding,
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::SyntaxError
    )));

    let unresolved = LintDriver::new(LintOptions {
        full: true,
        files: vec![bad_import],
        ..Default::default()
    })
    .run()
    .expect("run full lint on unresolved import");
    assert!(unresolved.failed());
    assert!(
        matches!(
            unresolved.findings(),
            [LintFinding::FileError {
                filename,
                error: IdlcError::Import(ImportError::Unresolved { import, .. }),
            }] if filename.ends_with("bad_import.idl") && import == "does_not_exist.idl"
        ),
        "{:?}",
        unresolved.findings()
    );
}

#[test]
fn full_lint_without_plugins_resolves_library_manifests_and_mounts() {
    let dir = tempfile::tempdir().expect("temp dir");
    let dep_dir = dir.path().join("shared");
    std::fs::create_dir_all(&dep_dir).expect("create shared dir");
    std::fs::write(
        dep_dir.join("types.idl"),
        "const unsigned long MAX_ITEMS = 4;\nstruct Shared { string id; };\n",
    )
    .expect("write shared types");
    std::fs::write(
        dep_dir.join("common.idl"),
        "struct Included { long count; };\n",
    )
    .expect("write included file");

    let app_dir = dir.path().join("app");
    std::fs::create_dir_all(&app_dir).expect("create app dir");
    std::fs::write(
        app_dir.join("xidl.toml"),
        "name = \"app\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n\n\
         [dependencies]\nshared = { path = \"../shared\" }\n",
    )
    .expect("write xidl.toml");
    std::fs::write(
        app_dir.join("api.idl"),
        "#include \"shared/common.idl\"\n\
         import \"shared/types.idl\";\n\
         struct Envelope {\n\
             Included meta;\n\
             types::Shared item;\n\
             sequence<long, types::MAX_ITEMS> slots;\n\
         };\n",
    )
    .expect("write valid api.idl");

    let clean = LintDriver::new(LintOptions {
        full: true,
        files: vec![app_dir.join("xidl.toml")],
        ..Default::default()
    })
    .run()
    .expect("full lint on valid library manifest");
    assert!(!clean.failed(), "{:?}", clean.findings());
    assert!(clean.findings().is_empty(), "{:?}", clean.findings());

    std::fs::write(
        app_dir.join("api.idl"),
        "#include \"shared/common.idl\"\n\
         import \"shared/types.idl\";\n\
         struct Bad {\n\
             Included meta;\n\
             sequence<long, 0> invalid_slots;\n\
         };\n",
    )
    .expect("write invalid api.idl");

    let invalid = LintDriver::new(LintOptions {
        full: true,
        files: vec![app_dir.join("xidl.toml")],
        ..Default::default()
    })
    .run()
    .expect("full lint on invalid library manifest");
    assert!(invalid.failed());
    assert!(invalid.findings().iter().any(|finding| matches!(
        finding,
        LintFinding::Compiler { diagnostic, .. }
            if diagnostic.code == DiagnosticCode::SemanticError
    )));
}
