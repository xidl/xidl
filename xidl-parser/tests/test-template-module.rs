const TEST_CASES: &[(&str, &str)] = &[(
    "template_module_dcl",
    r#"
        module MyTemplModule <typename T, struct S> {
        };

        module MyTemplModule <typename T, struct S, ::A a, A::B::C::D a> {
        };

        module MyTemplModule <typename T, struct S, long m> {
            alias MyTemplModule<T2, S2, m> MyTemplModule;
            interface Bar : A::Foo {};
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
    for (name, text) in TEST_CASES {
        let typed = xidl_parser::parser::parser_text(text).unwrap();
        let hir = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR");
        let snapshot = format!("hir__{name}");
        insta::assert_debug_snapshot!(snapshot, hir);
    }
}
