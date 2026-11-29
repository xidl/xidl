use crate::lint::{DiagnosticCode, lint};
use crate::parser::parser_text;

#[test]
fn declared_idl4_annotations_suppress_unknown_warnings_and_validate_arguments() {
    let source = r#"
@annotation jsonrpc {
    string value;
};
@annotation route_meta {
    string method;
    string path default "/";
};
@annotation trace_only {};
module vendor {
    @annotation tag {
        string label;
    };
};

@vendor::tag("v1")
struct TaggedUser {
    string id;
};

interface UserService {
    @jsonrpc("user.get")
    @route_meta(method = "GET", path = "/users/{id}")
    @trace_only
    string get_user(in string id);
};
"#;
    let ast = parser_text(source).expect("parse @annotation declarations");
    let diagnostics = lint(&ast);
    assert!(
        diagnostics.is_empty(),
        "unexpected diagnostics: {diagnostics:?}"
    );

    let spec = crate::pipeline::Pipeline::lower_typed_ast(
        ast,
        Default::default(),
        std::path::Path::new("annotations.idl"),
    )
    .expect("lower @annotation declarations to HIR");
    let printed = crate::hir::printer::IdlPrinter::render(&spec);
    assert!(printed.contains("@annotation jsonrpc {"), "{printed}");
    assert!(printed.contains("string path default \"/\";"), "{printed}");

    let bad = r#"
@annotation jsonrpc { string value; };
@annotation route_meta { string method; string path default "/"; };
@annotation trace_only {};
interface Bad {
    @jsonrpc
    @route_meta(unknown = "x")
    @route_meta("GET", "/a", "extra")
    @trace_only("extra")
    void f();
};
"#;
    let bad_diagnostics = lint(&parser_text(bad).unwrap());
    assert_eq!(bad_diagnostics.len(), 4, "{bad_diagnostics:?}");
    assert!(
        bad_diagnostics
            .iter()
            .all(|d| d.code == DiagnosticCode::BadAnnotationArgs)
    );
}

#[test]
fn declared_annotations_resolve_in_their_lexical_scope() {
    let source = r#"
module A {
    @annotation Tag {
        string label;
    };
    @Tag("ok") struct AItem {};
};
module B {
    @annotation Tag {
        string label;
        string category;
    };
    @Tag("one") struct BItem {};
};
@A::Tag("qualified") struct Qualified {};
@NoSuchTag("outside") struct Outside {};
"#;
    let diagnostics = lint(&parser_text(source).expect("parse scoped annotations"));
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == DiagnosticCode::BadAnnotationArgs)
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == DiagnosticCode::UnknownAnnotation)
    );
}

#[test]
fn annotation_body_declarations_are_linted_recursively() {
    let source = r#"
@annotation rich_meta {
    enum Mode { FAST, @relay_audit SAFE };
    const long LIMIT = 3;
    typedef struct Payload {
        @relay_audit string value;
    } PayloadAlias;
};
"#;
    let diagnostics = lint(&parser_text(source).expect("parse nested annotation declarations"));
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code == DiagnosticCode::UnknownAnnotation)
    );
}

#[test]
fn annotation_declaration_kind_survives_hir_lowering() {
    let typed = parser_text("@annotation interface Tag { string label; };")
        .expect("parse annotation declaration kind");
    let spec = crate::pipeline::Pipeline::lower_typed_ast(
        typed,
        Default::default(),
        "annotation-kind.idl",
    )
    .expect("lower annotation declaration");
    let crate::hir::Definition::AnnotationDcl(annotation) = &spec.0[0] else {
        panic!("expected annotation declaration");
    };
    assert_eq!(
        annotation.kind,
        Some(crate::hir::AnnotationDclKind::Declared)
    );
}

#[test]
fn annotation_declarations_support_nested_body_items_any_and_scoped_member_types() {
    let source = r#"
@annotation rich_meta {
    enum Mode { FAST, SAFE };
    const long MAX_RETRIES = 3;
    typedef string Label;
    Mode mode default FAST;
    any payload;
    Label tag;
};

interface Demo {
    @rich_meta("FAST", "ok", "v1")
    void ping();
};
"#;
    let ast = parser_text(source).expect("parse rich @annotation declaration");
    let diagnostics = lint(&ast);
    assert!(
        diagnostics.is_empty(),
        "unexpected diagnostics: {diagnostics:?}"
    );

    let spec = crate::pipeline::Pipeline::lower_typed_ast(
        ast,
        Default::default(),
        std::path::Path::new("rich_annotations.idl"),
    )
    .expect("lower rich @annotation declaration");
    let printed = crate::hir::printer::IdlPrinter::render(&spec);
    assert!(printed.contains("@annotation rich_meta {"), "{printed}");
    assert!(printed.contains("any payload;"), "{printed}");
    assert!(printed.contains("Label tag;"), "{printed}");
    assert!(printed.contains("enum Mode"), "{printed}");

    let too_few = r#"
@annotation pair {
    string first;
    string second;
};
interface Bad {
    @pair("only_one")
    void ping();
};
"#;
    let diags = lint(&parser_text(too_few).unwrap());
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].code, DiagnosticCode::BadAnnotationArgs);
}
