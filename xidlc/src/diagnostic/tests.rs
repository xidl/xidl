use super::*;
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
    assert!(matches!(converted, IdlcError::Diagnostics(_)));
}
