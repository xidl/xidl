use super::{TestResult, run_xidlc};
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;

#[test]
fn lint_json_and_sarif_emit_empty_reports_on_clean_files() -> TestResult<()> {
    let dir = TempDir::new()?;
    fs::write(
        dir.path().join("clean.idl"),
        "struct Account { string id; };\n",
    )?;

    let json_out = run_xidlc(dir.path(), &["lint", "--format", "json", "clean.idl"])?;
    assert_eq!(json_out.status.code(), Some(0));
    assert!(json_out.stderr.is_empty());
    let json_doc: Value = serde_json::from_slice(&json_out.stdout)?;
    assert_eq!(json_doc["schema_version"], 1);
    assert_eq!(json_doc["diagnostics"], Value::Array(vec![]));

    let sarif_out = run_xidlc(dir.path(), &["lint", "--format", "sarif", "clean.idl"])?;
    assert_eq!(sarif_out.status.code(), Some(0));
    assert!(sarif_out.stderr.is_empty());
    let sarif_doc: Value = serde_json::from_slice(&sarif_out.stdout)?;
    assert_eq!(
        sarif_doc["$schema"],
        "https://json.schemastore.org/sarif-2.1.0.json"
    );
    assert_eq!(sarif_doc["version"], "2.1.0");
    assert_eq!(sarif_doc["runs"][0]["tool"]["driver"]["name"], "xidlc");
    assert_eq!(
        sarif_doc["runs"][0]["tool"]["driver"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(
        sarif_doc["runs"][0]["tool"]["driver"]["informationUri"],
        "https://github.com/xidl/xidl"
    );
    assert_eq!(
        sarif_doc["runs"][0]["tool"]["driver"]["rules"],
        Value::Array(vec![])
    );
    assert_eq!(sarif_doc["runs"][0]["results"], Value::Array(vec![]));
    Ok(())
}

#[test]
fn lint_json_and_sarif_report_syntax_warnings_deny_and_suggestions() -> TestResult<()> {
    let dir = TempDir::new()?;
    fs::write(dir.path().join("broken.idl"), "struct Broken {")?;
    fs::write(
        dir.path().join("warn.idl"),
        "@doc(\"Note\") struct Item { string id; };\n",
    )?;
    fs::write(
        dir.path().join("typo.idl"),
        "struct Item { @optinal string extra; };\n",
    )?;

    let syntax_json = run_xidlc(dir.path(), &["lint", "--format", "json", "broken.idl"])?;
    assert_eq!(syntax_json.status.code(), Some(1));
    assert!(syntax_json.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&syntax_json.stdout)?;
    assert_eq!(doc["schema_version"], 1);
    let first = &doc["diagnostics"][0];
    assert_eq!(first["file"], "broken.idl");
    assert_eq!(first["severity"], "error");
    assert_eq!(first["code"], "syntax-error");
    assert!(first["message"].as_str().is_some_and(|msg| !msg.is_empty()));
    assert_eq!(first["line"], 1);
    assert_eq!(first["end_line"], 1);
    let col = first["column"].as_u64().ok_or("missing column")?;
    let end_col = first["end_column"].as_u64().ok_or("missing end_column")?;
    assert!(
        col >= 1 && end_col > col,
        "invalid columns {col}..{end_col}"
    );

    let warn_json = run_xidlc(dir.path(), &["lint", "--format", "json", "warn.idl"])?;
    assert_eq!(warn_json.status.code(), Some(0));
    assert!(warn_json.stderr.is_empty());
    let warn_doc: Value = serde_json::from_slice(&warn_json.stdout)?;
    assert_eq!(warn_doc["diagnostics"][0]["severity"], "warning");
    assert_eq!(warn_doc["diagnostics"][0]["code"], "unknown-annotation");

    let warn_sarif = run_xidlc(dir.path(), &["lint", "--format", "sarif", "warn.idl"])?;
    assert_eq!(warn_sarif.status.code(), Some(0));
    assert!(warn_sarif.stderr.is_empty());
    let warn_sarif_doc: Value = serde_json::from_slice(&warn_sarif.stdout)?;
    assert_eq!(
        warn_sarif_doc["runs"][0]["tool"]["driver"]["rules"],
        json!([{"id": "unknown-annotation"}])
    );
    assert_eq!(warn_sarif_doc["runs"][0]["results"][0]["level"], "warning");

    let deny_json = run_xidlc(
        dir.path(),
        &["lint", "--deny", "warnings", "--format", "json", "warn.idl"],
    )?;
    assert_eq!(deny_json.status.code(), Some(1));
    assert!(deny_json.stderr.is_empty());
    let deny_doc: Value = serde_json::from_slice(&deny_json.stdout)?;
    assert_eq!(deny_doc, warn_doc);

    let deny_sarif = run_xidlc(
        dir.path(),
        &[
            "lint", "--deny", "warnings", "--format", "sarif", "warn.idl",
        ],
    )?;
    assert_eq!(deny_sarif.status.code(), Some(1));
    assert!(deny_sarif.stderr.is_empty());
    let sarif_doc: Value = serde_json::from_slice(&deny_sarif.stdout)?;
    assert_eq!(sarif_doc, warn_sarif_doc);
    let result = &sarif_doc["runs"][0]["results"][0];
    assert_eq!(result["ruleId"], "unknown-annotation");
    assert!(
        result["message"]["text"]
            .as_str()
            .is_some_and(|msg| !msg.is_empty())
    );
    assert_eq!(
        result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "warn.idl"
    );
    assert_eq!(
        result["locations"][0]["physicalLocation"]["region"]["startLine"],
        1
    );
    assert_eq!(
        result["locations"][0]["physicalLocation"]["region"]["startColumn"],
        1
    );

    let typo_json = run_xidlc(dir.path(), &["lint", "--format", "json", "typo.idl"])?;
    assert_eq!(typo_json.status.code(), Some(1));
    assert!(typo_json.stderr.is_empty());
    let typo_doc: Value = serde_json::from_slice(&typo_json.stdout)?;
    assert_eq!(typo_doc["diagnostics"][0]["code"], "misspelled-annotation");
    assert_eq!(typo_doc["diagnostics"][0]["suggestion"], "optional");

    let typo_sarif = run_xidlc(dir.path(), &["lint", "--format", "sarif", "typo.idl"])?;
    assert_eq!(typo_sarif.status.code(), Some(1));
    assert!(typo_sarif.stderr.is_empty());
    let typo_sarif_doc: Value = serde_json::from_slice(&typo_sarif.stdout)?;
    assert_eq!(
        typo_sarif_doc["runs"][0]["results"][0]["properties"]["suggestion"],
        "optional"
    );

    let text_default = run_xidlc(dir.path(), &["lint", "warn.idl"])?;
    let text_explicit = run_xidlc(dir.path(), &["lint", "--format", "text", "warn.idl"])?;
    assert_eq!(text_default.status.code(), Some(0));
    assert_eq!(text_explicit.status.code(), Some(0));
    assert!(text_default.stdout.is_empty());
    assert!(text_explicit.stdout.is_empty());
    assert_eq!(text_default.stderr, text_explicit.stderr);
    let text_stderr = String::from_utf8(text_default.stderr)?;
    assert!(
        text_stderr.contains("warn.idl:1:1: warning[unknown-annotation]:"),
        "{text_stderr}"
    );
    Ok(())
}

#[test]
fn lint_full_and_missing_files_emit_structured_json_and_sarif() -> TestResult<()> {
    let dir = TempDir::new()?;
    fs::write(
        dir.path().join("bad_http.idl"),
        "\
struct Widget { string id; };
interface Widgets {
    @post(path=\"/widgets\") @http(400) Widget create();
};
",
    )?;
    fs::write(
        dir.path().join("bad_seq.idl"),
        "struct Bad { sequence<long, 0> values; };\n",
    )?;
    fs::write(dir.path().join("broken.idl"), "struct Broken {")?;
    fs::write(
        dir.path().join("bad_import.idl"),
        "import \"does_not_exist.idl\";\nstruct Item { long x; };\n",
    )?;

    let full_json = run_xidlc(
        dir.path(),
        &[
            "lint",
            "--full",
            "--protocol",
            "http",
            "--format",
            "json",
            "bad_http.idl",
        ],
    )?;
    assert_eq!(full_json.status.code(), Some(1));
    assert!(full_json.stderr.is_empty());
    let full_doc: Value = serde_json::from_slice(&full_json.stdout)?;
    let protocol_diag = full_doc["diagnostics"]
        .as_array()
        .ok_or("missing diagnostics array")?
        .iter()
        .find(|item| item["code"] == "protocol-error")
        .ok_or("missing protocol-error diagnostic")?;
    assert_eq!(protocol_diag["file"], "bad_http.idl");
    assert_eq!(protocol_diag["severity"], "error");
    assert_eq!(protocol_diag["location"], "Widgets::create");
    assert!(
        protocol_diag["message"]
            .as_str()
            .is_some_and(|msg| msg.contains("200..=299"))
    );

    let full_sarif = run_xidlc(
        dir.path(),
        &[
            "lint",
            "--full",
            "--protocol",
            "http",
            "--format",
            "sarif",
            "bad_http.idl",
        ],
    )?;
    assert_eq!(full_sarif.status.code(), Some(1));
    assert!(full_sarif.stderr.is_empty());
    let full_sarif_doc: Value = serde_json::from_slice(&full_sarif.stdout)?;
    let sarif_result = full_sarif_doc["runs"][0]["results"]
        .as_array()
        .ok_or("missing sarif results")?
        .iter()
        .find(|item| item["ruleId"] == "protocol-error")
        .ok_or("missing protocol-error result")?;
    assert_eq!(sarif_result["level"], "error");
    assert_eq!(
        sarif_result["locations"][0]["logicalLocations"][0],
        json!({"name": "create", "fullyQualifiedName": "Widgets::create"})
    );

    let seq_json = run_xidlc(
        dir.path(),
        &["lint", "--full", "--format", "json", "bad_seq.idl"],
    )?;
    assert_eq!(seq_json.status.code(), Some(1));
    assert!(seq_json.stderr.is_empty());
    let seq_doc: Value = serde_json::from_slice(&seq_json.stdout)?;
    assert_eq!(seq_doc["diagnostics"][0]["code"], "semantic-error");

    let full_syntax = run_xidlc(
        dir.path(),
        &["lint", "--full", "--format", "json", "broken.idl"],
    )?;
    assert_eq!(full_syntax.status.code(), Some(1));
    assert!(full_syntax.stderr.is_empty());
    let full_syntax_doc: Value = serde_json::from_slice(&full_syntax.stdout)?;
    assert_eq!(full_syntax_doc["diagnostics"][0]["code"], "syntax-error");

    let bad_import = run_xidlc(
        dir.path(),
        &["lint", "--full", "--format", "json", "bad_import.idl"],
    )?;
    assert_eq!(bad_import.status.code(), Some(1));
    assert!(bad_import.stderr.is_empty());
    let bad_import_doc: Value = serde_json::from_slice(&bad_import.stdout)?;
    assert_eq!(bad_import_doc["diagnostics"][0]["file"], "bad_import.idl");
    assert_eq!(bad_import_doc["diagnostics"][0]["severity"], "error");
    assert_eq!(bad_import_doc["diagnostics"][0]["code"], "file_error");
    assert!(
        bad_import_doc["diagnostics"][0]["message"]
            .as_str()
            .is_some_and(|msg| msg.contains("does_not_exist.idl"))
    );

    for extra_args in [
        &["lint", "--format", "json", "missing.idl"][..],
        &["lint", "--full", "--format", "json", "missing.idl"][..],
    ] {
        let missing_json = run_xidlc(dir.path(), extra_args)?;
        assert_eq!(missing_json.status.code(), Some(1));
        assert!(missing_json.stderr.is_empty());
        let missing_doc: Value = serde_json::from_slice(&missing_json.stdout)?;
        assert_eq!(missing_doc["schema_version"], 1);
        let item = &missing_doc["diagnostics"][0];
        assert_eq!(item["file"], "missing.idl");
        assert_eq!(item["severity"], "error");
        assert_eq!(item["code"], "file_error");
        assert!(item["message"].as_str().is_some_and(|msg| !msg.is_empty()));
        assert!(item.get("line").is_none());
        assert!(item.get("location").is_none());
    }

    let missing_sarif = run_xidlc(dir.path(), &["lint", "--format", "sarif", "missing.idl"])?;
    assert_eq!(missing_sarif.status.code(), Some(1));
    assert!(missing_sarif.stderr.is_empty());
    let missing_sarif_doc: Value = serde_json::from_slice(&missing_sarif.stdout)?;
    assert_eq!(
        missing_sarif_doc["runs"][0]["tool"]["driver"]["rules"],
        json!([{"id": "file_error"}])
    );
    let res = &missing_sarif_doc["runs"][0]["results"][0];
    assert_eq!(res["ruleId"], "file_error");
    assert_eq!(res["level"], "error");
    assert_eq!(
        res["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "missing.idl"
    );
    assert!(
        res["locations"][0]["physicalLocation"]
            .get("region")
            .is_none()
    );
    assert!(res["locations"][0].get("logicalLocations").is_none());
    Ok(())
}

#[test]
fn lint_multi_file_aggregates_diagnostics_and_deduplicates_sarif_rules() -> TestResult<()> {
    let dir = TempDir::new()?;
    fs::write(
        dir.path().join("first.idl"),
        "@doc(\"First\") struct A { string id; };\n",
    )?;
    fs::write(
        dir.path().join("second.idl"),
        "@doc(\"Second\") struct B { string id; };\n",
    )?;
    fs::write(
        dir.path().join("typo.idl"),
        "struct C { @optinal string extra; };\n",
    )?;

    let json_out = run_xidlc(
        dir.path(),
        &[
            "lint",
            "--format",
            "json",
            "first.idl",
            "second.idl",
            "typo.idl",
        ],
    )?;
    assert_eq!(json_out.status.code(), Some(1));
    assert!(json_out.stderr.is_empty());
    let json_doc: Value = serde_json::from_slice(&json_out.stdout)?;
    assert_eq!(json_doc["schema_version"], 1);
    let diags = json_doc["diagnostics"]
        .as_array()
        .ok_or("missing diagnostics array")?;
    assert_eq!(diags.len(), 3);
    assert_eq!(diags[0]["file"], "first.idl");
    assert_eq!(diags[0]["code"], "unknown-annotation");
    assert_eq!(diags[1]["file"], "second.idl");
    assert_eq!(diags[1]["code"], "unknown-annotation");
    assert_eq!(diags[2]["file"], "typo.idl");
    assert_eq!(diags[2]["code"], "misspelled-annotation");

    let sarif_out = run_xidlc(
        dir.path(),
        &[
            "lint",
            "--format",
            "sarif",
            "first.idl",
            "second.idl",
            "typo.idl",
        ],
    )?;
    assert_eq!(sarif_out.status.code(), Some(1));
    assert!(sarif_out.stderr.is_empty());
    let sarif_doc: Value = serde_json::from_slice(&sarif_out.stdout)?;
    assert_eq!(
        sarif_doc["runs"][0]["tool"]["driver"]["rules"],
        json!([
            {"id": "unknown-annotation"},
            {"id": "misspelled-annotation"},
        ])
    );
    let results = sarif_doc["runs"][0]["results"]
        .as_array()
        .ok_or("missing sarif results")?;
    assert_eq!(results.len(), 3);
    let uris: Vec<Option<&str>> = results
        .iter()
        .map(|item| item["locations"][0]["physicalLocation"]["artifactLocation"]["uri"].as_str())
        .collect();
    assert_eq!(
        uris,
        vec![Some("first.idl"), Some("second.idl"), Some("typo.idl")]
    );
    Ok(())
}
