use super::*;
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
fn plugin_locations_prefer_valid_byte_spans_then_symbols_then_the_unit() {
    let source = "line\néX";
    let mut item = LintDiagnostic {
        unit_id: "a".into(),
        code: "custom".into(),
        severity: Severity::Error,
        message: "invalid".into(),
        span: Some(7..8),
        location: Some("M::field".into()),
        suggestion: Some("rename the field".into()),
    };
    let render =
        |item: &LintDiagnostic| DiagnosticDisplay::from_lint("a.idl", source, item).to_string();
    assert_eq!(
        render(&item),
        "a.idl:2:2: error[custom]: invalid\n  help: rename the field"
    );
    item.suggestion = None;
    for span in [Some(6..7), Some(0..0), Some(7..90), None] {
        item.span = span;
        assert_eq!(render(&item), "a.idl (M::field): error[custom]: invalid");
    }
    item.location = None;
    assert_eq!(render(&item), "a.idl: error[custom]: invalid");
}
