use super::{Diagnostic, DiagnosticBag, DiagnosticCode};

#[test]
fn diagnostic_bag_tracks_errors_and_sorts_by_span() {
    let mut bag = DiagnosticBag::new();
    assert!(bag.is_empty());
    assert!(!bag.has_errors());
    assert!(bag.first_error().is_none());

    bag.push(
        Diagnostic::warning(DiagnosticCode::UnknownAnnotation, 20..25, "unknown")
            .with_suggestion("known"),
    );
    bag.push(Diagnostic::warning(
        DiagnosticCode::UnknownAnnotation,
        20..22,
        "shorter",
    ));
    assert!(!bag.has_errors());
    assert!(bag.first_error().is_none());
    assert_eq!(bag.as_slice().len(), 2);

    bag.push(
        Diagnostic::error(DiagnosticCode::SemanticError, 0..0, "bad union")
            .with_location("MyUnion"),
    );
    assert!(bag.has_errors());
    let first = bag.first_error().expect("first error");
    assert!(first.message.contains("bad union"));

    let sorted = bag.into_sorted();
    assert_eq!(sorted[0].span, 0..0);
    assert_eq!(sorted[0].location.as_deref(), Some("MyUnion"));
    assert_eq!(sorted[1].span, 20..22);
    assert_eq!(sorted[2].span, 20..25);
    assert_eq!(sorted[2].suggestion.as_deref(), Some("known"));
}

#[test]
fn diagnostic_code_strings_are_stable() {
    assert_eq!(DiagnosticCode::SyntaxError.as_str(), "syntax-error");
    assert_eq!(DiagnosticCode::SemanticError.as_str(), "semantic-error");
    assert_eq!(DiagnosticCode::VersioningError.as_str(), "versioning-error");
    assert_eq!(DiagnosticCode::ProtocolError.as_str(), "protocol-error");
}

#[test]
fn diagnostic_bag_dedup_preserves_order_and_removes_duplicates() {
    let mut bag = DiagnosticBag::new();
    let first = Diagnostic::error(DiagnosticCode::SemanticError, 0..0, "dup").with_location("A");
    let second = Diagnostic::error(DiagnosticCode::ProtocolError, 0..0, "other").with_location("B");
    bag.push(first.clone());
    bag.push(second.clone());
    bag.push(first.clone());
    bag.dedup();
    assert_eq!(bag.as_slice(), &[first, second]);
}
