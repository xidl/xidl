use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use super::names::GoIdentSanitizer;
use super::{GoJsonRpcGenerator, GoJsonRpcRenderMode};
use crate::jsonrpc::Artifact;

fn parse_jsonrpc_doc(source: &str) -> xidl_parser::jsonrpc_hir::JsonRpcHirDocument {
    let typed = xidl_parser::parser::parser_text(source).expect("parse idl");
    let spec = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        Path::new("service.idl"),
    )
    .expect("lower hir");
    xidl_parser::jsonrpc_hir::project(&spec).expect("jsonrpc hir")
}

#[test]
fn render_mode_validates_client_and_server_flags() {
    let default_mode = GoJsonRpcRenderMode::from_properties(&HashMap::new()).expect("default");
    assert!(default_mode.enable_client);
    assert!(default_mode.enable_server);

    let err = GoJsonRpcRenderMode::from_properties(&HashMap::from([
        ("enable_client".to_string(), serde_json::json!(false)),
        ("enable_server".to_string(), serde_json::json!(false)),
    ]))
    .expect_err("empty mode must error");
    assert!(err.to_string().contains("enable_client or enable_server"));
}

#[test]
fn ident_sanitizer_escapes_keywords_predeclared_and_locals() {
    assert_eq!(GoIdentSanitizer::param_arg("type"), "type_");
    assert_eq!(GoIdentSanitizer::param_arg("ctx"), "ctx_");
    assert_eq!(GoIdentSanitizer::param_arg("string"), "string_");
    assert_eq!(GoIdentSanitizer::param_arg("user_id"), "userId");
    assert_eq!(GoIdentSanitizer::param_arg("1st"), "arg1St");
    assert_eq!(GoIdentSanitizer::exported_method("get_user"), "GetUser");
    assert_eq!(GoIdentSanitizer::exported_method(""), "Method");

    let mut used = BTreeSet::new();
    assert_eq!(GoIdentSanitizer::dedup("item", &mut used), "item");
    assert_eq!(GoIdentSanitizer::dedup("item", &mut used), "item2");
    assert_eq!(GoIdentSanitizer::dedup("item", &mut used), "item3");
}

#[test]
fn generator_emits_only_model_artifact_when_no_interfaces_exist() {
    let doc = parse_jsonrpc_doc("struct OnlyModel { string id; };");
    let artifacts =
        GoJsonRpcGenerator::generate(doc, Path::new("models.idl"), HashMap::new()).expect("gen");
    assert_eq!(artifacts.len(), 1);
    assert!(matches!(&artifacts[0], Artifact::Hir(hir) if hir.lang == "go"));
}

#[test]
fn generator_supports_client_only_and_server_only_modes() {
    let source = r#"
        module math {
            interface Calc {
                long add(in long a, in long b);
            };
        };
    "#;
    let client_only = GoJsonRpcGenerator::generate(
        parse_jsonrpc_doc(source),
        Path::new("calc.idl"),
        HashMap::from([
            ("enable_client".to_string(), serde_json::json!(true)),
            ("enable_server".to_string(), serde_json::json!(false)),
        ]),
    )
    .expect("client-only");
    let Artifact::File(client_file) = &client_only[0] else {
        panic!("expected file artifact");
    };
    assert_eq!(client_file.path, "calc_jsonrpc.go");
    assert!(client_file.content.contains("type MathCalcClient struct"));
    assert!(
        !client_file
            .content
            .contains("type MathCalcService interface")
    );

    let server_only = GoJsonRpcGenerator::generate(
        parse_jsonrpc_doc(source),
        Path::new("calc.idl"),
        HashMap::from([
            ("enable_client".to_string(), serde_json::json!(false)),
            ("enable_server".to_string(), serde_json::json!(true)),
        ]),
    )
    .expect("server-only");
    let Artifact::File(server_file) = &server_only[0] else {
        panic!("expected file artifact");
    };
    assert!(
        server_file
            .content
            .contains("type MathCalcService interface")
    );
    assert!(!server_file.content.contains("type MathCalcClient struct"));
}
