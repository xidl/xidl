use std::collections::HashMap;
use xidlc::driver::frontend::{HirGen, TypedAstGen};

#[test]
fn jsonrpc_hir_and_rest_hir_aliases_generate_json_without_recursion() {
    let source = "interface Echo { string ping(in string msg); };";
    for lang in [
        "jsonrpc-hir",
        "jsonrpc_hir",
        "rest-hir",
        "rest_hir",
        "hir",
        "typed-ast",
        "typed_ast",
    ] {
        let files = xidlc::generate_from_source(lang, source, HashMap::new())
            .unwrap_or_else(|err| panic!("target '{lang}' failed: {err}"));
        assert_eq!(files.len(), 1, "target '{lang}' should emit one file");
        let parsed: serde_json::Value =
            serde_json::from_str(files[0].content()).expect("IR output should be valid JSON");
        assert!(
            parsed.is_object() || parsed.is_array(),
            "target '{lang}' should emit valid JSON payload"
        );
    }
}

#[test]
fn hir_and_typed_ast_stages_return_typed_errors_when_contract_violated() {
    let hir_err = HirGen
        .compile_source("struct Empty { long id; };", "input.idl", HashMap::new())
        .expect_err("HirGen should reject missing target_lang property");
    assert!(
        hir_err
            .to_string()
            .contains("missing required property 'target_lang'"),
        "{hir_err}"
    );

    let typed = xidl_parser::parser::parser_text("struct Empty { long id; };").expect("parse");
    let ast_err = TypedAstGen
        .emit(
            &typed,
            "input.idl".into(),
            &HashMap::from([(
                xidl_parser::versioning::API_VERSION_PROPERTY.to_string(),
                serde_json::json!("v1"),
            )]),
        )
        .expect_err("TypedAstGen should reject API version selection");
    assert!(
        ast_err
            .to_string()
            .contains("typed-ast output does not apply an API version selection"),
        "{ast_err}"
    );
}
