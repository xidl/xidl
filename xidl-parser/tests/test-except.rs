const TEST_CASES: &[(&str, &str)] = &[(
    "except_dcl",
    r#"
        exception HelloWorld {
            u8 a;
            u16 b[10];
            string c[10][20];
            sequence<u8> c;
            string<20> d;
            wstring<20> d;
            fixed<1,2> d;
        };
    "#,
)];

// The HIR runs the canonical wire-name check, so repeated declarator names
// that the raw grammar accepts must stay out of the lowered fixture.
const HIR_TEST_CASES: &[(&str, &str)] = &[(
    "except_dcl",
    r#"
        exception HelloWorld {
            u8 a;
            u16 b[10];
            string c[10][20];
            sequence<u8> c2;
            string<20> d;
            wstring<20> d2;
            fixed<1,2> d3;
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
