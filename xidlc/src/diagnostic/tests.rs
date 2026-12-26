use super::*;
use serde_json::Value;
use std::path::PathBuf;
use xidl_parser::diagnostic::DiagnosticCode;

#[test]
fn built_in_annotation_suggestions_keep_the_original_format() {
    let item = Diagnostic::warning(DiagnosticCode::MisspelledAnnotation, 0..4, "unknown")
        .with_suggestion("get");
    assert_eq!(
        DiagnosticDisplay::new("a.idl", "@gte", &item).to_string(),
        "a.idl:1:1: warning[misspelled-annotation]: unknown\n  did you mean `@get`?"
    );
}

#[test]
fn external_locations_prefer_valid_byte_spans_then_symbols_then_the_unit() {
    let source = "line\néX";
    let mut span = Some(7..8);
    let mut location = Some("M::field");
    let mut suggestion = Some("rename the field");
    let render = |span: Option<&Range<usize>>, location: Option<&str>, suggestion: Option<&str>| {
        DiagnosticDisplay::from_external(
            "a.idl",
            source,
            ExternalDiagnostic {
                code: "custom",
                severity: Severity::Error,
                message: "invalid",
                span,
                location,
                suggestion,
            },
        )
        .to_string()
    };
    assert_eq!(
        render(span.as_ref(), location, suggestion),
        "a.idl:2:2: error[custom]: invalid\n  help: rename the field"
    );
    suggestion = None;
    for invalid_span in [Some(6..7), Some(0..0), Some(7..90), None] {
        span = invalid_span;
        assert_eq!(
            render(span.as_ref(), location, suggestion),
            "a.idl (M::field): error[custom]: invalid"
        );
    }
    location = None;
    assert_eq!(
        render(span.as_ref(), location, suggestion),
        "a.idl: error[custom]: invalid"
    );
}

#[test]
fn runner_converts_import_diagnostics_without_error_module_cycle() {
    let import_err = ImportError::Diagnostics {
        path: PathBuf::from("broken.idl"),
        source: "struct Broken {".to_string(),
        diagnostics: vec![Diagnostic::error(
            DiagnosticCode::SyntaxError,
            0..6,
            "unexpected EOF",
        )],
    };
    let converted = DiagnosticRunner::new_idl().from_import_error(import_err);
    let IdlcError::Diagnostics(list) = converted else {
        panic!("expected Diagnostics error, got {converted:?}");
    };
    assert_eq!(list.diagnostics.len(), 1);
    assert_eq!(list.diagnostics[0].filename, "broken.idl");
    assert_eq!(list.diagnostics[0].label, "unexpected EOF");
}

#[test]
fn empty_diagnostic_report_renders_valid_json_and_sarif() {
    let report = DiagnosticReport::new();

    let json_text = report.to_json_pretty().expect("serialize empty json");
    let json_doc: Value = serde_json::from_str(&json_text).expect("parse empty json");
    assert_eq!(json_doc["schema_version"], 1);
    assert_eq!(json_doc["diagnostics"], Value::Array(vec![]));

    let sarif_text = report.to_sarif_pretty().expect("serialize empty sarif");
    let sarif_doc: Value = serde_json::from_str(&sarif_text).expect("parse empty sarif");
    assert_eq!(
        sarif_doc["$schema"],
        "https://json.schemastore.org/sarif-2.1.0.json"
    );
    assert_eq!(sarif_doc["version"], "2.1.0");
    let driver = &sarif_doc["runs"][0]["tool"]["driver"];
    assert_eq!(driver["name"], "xidlc");
    assert_eq!(driver["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(driver["informationUri"], "https://github.com/xidl/xidl");
    assert_eq!(driver["rules"], Value::Array(vec![]));
    assert_eq!(sarif_doc["runs"][0]["results"], Value::Array(vec![]));
}

#[test]
fn diagnostic_report_computes_utf8_and_multiline_regions_and_omits_invalid_spans() {
    let source = "line1\néX\nend";
    let mut report = DiagnosticReport::new();

    let compiler_utf8 = Diagnostic::warning(DiagnosticCode::MisspelledAnnotation, 8..9, "typo")
        .with_suggestion("get");
    report.push(DiagnosticRecord::from_compiler(
        "api.idl",
        source,
        &compiler_utf8,
    ));

    let multiline = Diagnostic::error(DiagnosticCode::SyntaxError, 2..13, "multiline");
    report.push(DiagnosticRecord::from_compiler(
        "api.idl", source, &multiline,
    ));

    let spanless = Diagnostic::error(DiagnosticCode::ProtocolError, 0..0, "bad route")
        .with_location("Items::list");
    report.push(DiagnosticRecord::from_compiler(
        "api.idl", source, &spanless,
    ));

    for invalid_span in [
        Some(7..8),
        Some(6..7),
        Some(0..99),
        Some(Range { start: 5, end: 2 }),
        Some(0..0),
        None,
    ] {
        report.push(DiagnosticRecord::from_external(
            "ext.idl",
            source,
            ExternalDiagnostic {
                code: "ext-invalid",
                severity: Severity::Warning,
                message: "invalid span",
                span: invalid_span.as_ref(),
                location: Some(""),
                suggestion: Some(""),
            },
        ));
    }

    let valid_ext_span = 8..9;
    report.push(DiagnosticRecord::from_external(
        "ext.idl",
        source,
        ExternalDiagnostic {
            code: "ext-valid",
            severity: Severity::Error,
            message: "valid span",
            span: Some(&valid_ext_span),
            location: Some("Pkg::Type"),
            suggestion: Some("rename"),
        },
    ));

    report.push(DiagnosticRecord::from_file_error(
        "missing.idl",
        "no such file",
    ));

    let json_doc: Value =
        serde_json::from_str(&report.to_json_pretty().expect("json")).expect("parse json");
    let items = json_doc["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(items.len(), 11);

    assert_eq!(items[0]["file"], "api.idl");
    assert_eq!(items[0]["severity"], "warning");
    assert_eq!(items[0]["code"], "misspelled-annotation");
    assert_eq!(items[0]["line"], 2);
    assert_eq!(items[0]["column"], 2);
    assert_eq!(items[0]["end_line"], 2);
    assert_eq!(items[0]["end_column"], 3);
    assert_eq!(items[0]["suggestion"], "get");
    assert!(items[0].get("location").is_none());

    assert_eq!(items[1]["line"], 1);
    assert_eq!(items[1]["column"], 3);
    assert_eq!(items[1]["end_line"], 3);
    assert_eq!(items[1]["end_column"], 4);

    assert!(items[2].get("line").is_none());
    assert!(items[2].get("column").is_none());
    assert!(items[2].get("end_line").is_none());
    assert!(items[2].get("end_column").is_none());
    assert_eq!(items[2]["location"], "Items::list");

    for invalid_item in &items[3..9] {
        assert!(invalid_item.get("line").is_none());
        assert!(invalid_item.get("column").is_none());
        assert!(invalid_item.get("end_line").is_none());
        assert!(invalid_item.get("end_column").is_none());
        assert!(invalid_item.get("location").is_none());
        assert!(invalid_item.get("suggestion").is_none());
    }

    assert_eq!(items[9]["line"], 2);
    assert_eq!(items[9]["column"], 2);
    assert_eq!(items[9]["end_line"], 2);
    assert_eq!(items[9]["end_column"], 3);
    assert_eq!(items[9]["location"], "Pkg::Type");
    assert_eq!(items[9]["suggestion"], "rename");

    assert_eq!(items[10]["file"], "missing.idl");
    assert_eq!(items[10]["severity"], "error");
    assert_eq!(items[10]["code"], "file_error");
    assert_eq!(items[10]["message"], "no such file");
    assert!(items[10].get("line").is_none());
    assert!(items[10].get("location").is_none());
    assert!(items[10].get("suggestion").is_none());
}

#[test]
fn sarif_deduplicates_rules_in_order_and_serializes_regions_suggestions_and_locations() {
    let mut report = DiagnosticReport::new();
    let first = Diagnostic::warning(DiagnosticCode::MisspelledAnnotation, 0..4, "first typo")
        .with_suggestion("get");
    let second = Diagnostic::warning(DiagnosticCode::MisspelledAnnotation, 0..4, "second typo");
    let third = Diagnostic::error(DiagnosticCode::SemanticError, 0..0, "semantic")
        .with_location("MyStruct");
    let ext_span = 0..4;

    report.push(DiagnosticRecord::from_compiler(
        "dir\\a.idl",
        "@gte",
        &first,
    ));
    report.push(DiagnosticRecord::from_file_error("dir\\b.idl", "io fail"));
    report.push(DiagnosticRecord::from_compiler(
        "dir\\c.idl",
        "@gte",
        &second,
    ));
    report.push(DiagnosticRecord::from_compiler("dir\\d.idl", "", &third));
    report.push(DiagnosticRecord::from_external(
        "dir\\e.idl",
        "abcd",
        ExternalDiagnostic {
            code: "ext-nested",
            severity: Severity::Error,
            message: "nested symbol",
            span: Some(&ext_span),
            location: Some("Pkg::Items::list"),
            suggestion: Some(""),
        },
    ));
    report.push(DiagnosticRecord::from_external(
        "dir\\f.idl",
        "",
        ExternalDiagnostic {
            code: "ext-trailing",
            severity: Severity::Warning,
            message: "trailing separator",
            span: None,
            location: Some("Pkg::"),
            suggestion: None,
        },
    ));

    let sarif_doc: Value =
        serde_json::from_str(&report.to_sarif_pretty().expect("sarif")).expect("parse sarif");
    let rules = sarif_doc["runs"][0]["tool"]["driver"]["rules"]
        .as_array()
        .expect("rules");
    assert_eq!(
        rules,
        &vec![
            serde_json::json!({"id": "misspelled-annotation"}),
            serde_json::json!({"id": "file_error"}),
            serde_json::json!({"id": "semantic-error"}),
            serde_json::json!({"id": "ext-nested"}),
            serde_json::json!({"id": "ext-trailing"}),
        ]
    );

    let results = sarif_doc["runs"][0]["results"].as_array().expect("results");
    assert_eq!(results.len(), 6);

    assert_eq!(results[0]["message"]["text"], "first typo");
    assert_eq!(results[0]["level"], "warning");
    assert_eq!(results[0]["properties"]["suggestion"], "get");
    assert_eq!(
        results[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "dir/a.idl"
    );
    assert_eq!(
        results[0]["locations"][0]["physicalLocation"]["region"],
        serde_json::json!({"startLine": 1, "startColumn": 1, "endLine": 1, "endColumn": 5})
    );
    assert!(results[0]["locations"][0].get("logicalLocations").is_none());

    assert_eq!(results[1]["level"], "error");
    assert_eq!(results[1]["message"]["text"], "io fail");
    assert!(results[1].get("properties").is_none());
    assert!(
        results[1]["locations"][0]["physicalLocation"]
            .get("region")
            .is_none()
    );

    assert!(results[2].get("properties").is_none());

    assert_eq!(
        results[3]["locations"][0]["logicalLocations"][0],
        serde_json::json!({"name": "MyStruct", "fullyQualifiedName": "MyStruct"})
    );

    assert_eq!(results[4]["message"]["text"], "nested symbol");
    assert!(results[4].get("properties").is_none());
    assert_eq!(
        results[4]["locations"][0]["logicalLocations"][0],
        serde_json::json!({"name": "list", "fullyQualifiedName": "Pkg::Items::list"})
    );

    assert_eq!(
        results[5]["locations"][0]["logicalLocations"][0],
        serde_json::json!({"name": "Pkg::", "fullyQualifiedName": "Pkg::"})
    );
    assert!(
        results[5]["locations"][0]["physicalLocation"]
            .get("region")
            .is_none()
    );
}
