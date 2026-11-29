const TEST_CASES: &[(&str, &str)] = &[
    ("struct_empty", ""),
    ("struct_simple", "struct A;"),
    (
        "struct_recursive",
        r#"
            struct Node;
            struct Node {
                Node next;
                @optional Node prev;
                sequence<Node> children;
            };
        "#,
    ),
    (
        "struct_def",
        r#"
            struct A {};
            struct A {
                int32 a;
            };
            struct A {
                ::A::b a;
            };
            struct A: B {};

            struct _A {};

            struct _Custom {
                Inner var_inner;
            };

            struct HelloWorld {
                u8 a;
                u16 b[10];
                string c[10][20];
                sequence<u8> c;
                string<20> d;
                wstring<20> d;
                // fixed<1,2> d;
                any d;
            };
        "#,
    ),
];

// The HIR runs the canonical wire-name check, so repeated declarator names
// that the raw grammar accepts must stay out of the lowered fixture.
const HIR_TEST_CASES: &[(&str, &str)] = &[(
    "struct_def",
    r#"
            struct HelloWorld {
                u8 a;
                u16 b[10];
                string c[10][20];
                sequence<u8> c2;
                string<20> d;
                wstring<20> d2;
                // fixed<1,2> d;
                any d3;
            };
        "#,
)];

#[test]
fn test_typed_ast() {
    for (name, text) in TEST_CASES {
        let ast = xidl_parser::parser::parser_text(text).unwrap();
        let snapshot = format!("typed_ast__{name}");
        insta::assert_debug_snapshot!(snapshot, ast);
    }
}

#[test]
fn test_hir() {
    for (name, text) in HIR_TEST_CASES {
        let typed = xidl_parser::parser::parser_text(text).unwrap();
        let hir = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR");
        let snapshot = format!("hir__{name}");
        insta::assert_debug_snapshot!(snapshot, hir);
    }
}
