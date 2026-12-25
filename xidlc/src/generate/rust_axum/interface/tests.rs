use std::collections::HashMap;
use std::path::Path;

fn generate_axum(idl: &str) -> String {
    let typed = xidl_parser::parser::parser_text(idl).expect("parse idl");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower hir");
    let rest_hir = xidl_parser::rest_hir::project(&spec).expect("project rest hir");
    let artifacts = crate::generate::rust_axum::generate(
        rest_hir,
        Path::new("api.idl"),
        HashMap::from([
            (
                crate::targets::ENABLE_CLIENT_PROPERTY.to_string(),
                serde_json::Value::Bool(true),
            ),
            (
                crate::targets::ENABLE_SERVER_PROPERTY.to_string(),
                serde_json::Value::Bool(true),
            ),
        ]),
    )
    .expect("generate rust-axum");
    artifacts[0]
        .try_as_file()
        .expect("file artifact")
        .content
        .clone()
}

#[test]
fn attribute_operations_honor_api_key_auth_requirements() {
    let generated = generate_axum(
        r#"
        @api_key(in = "header", name = "X-Api-Key")
        interface Settings {
            attribute string theme;
        };
        "#,
    );
    assert!(
        generated.contains("xidl_auth: xidl_rust_axum::ApiKeyAuth"),
        "api_key-protected attribute must wire auth into server and request types:\n{generated}"
    );
    assert!(
        generated.contains("struct SettingsGetAttributeThemeRequest"),
        "api_key-protected attribute getter must emit a request struct carrying auth:\n{generated}"
    );
    assert!(
        generated.contains("extract_api_key("),
        "api_key-protected attribute must extract the API key on the server:\n{generated}"
    );
}

#[test]
fn response_conversion_expressions_do_not_corrupt_param_named_into() {
    let generated = generate_axum(
        r#"
        struct Payload {
            string id;
        };
        interface Items {
            @get(path = "/items")
            void fetch(out Payload into);
        };
        "#,
    );
    assert!(
        generated.contains("Self { into: value.into() }"),
        "client response conversion must use precomputed value_in_expr without string replace:\n{generated}"
    );
    assert!(
        generated.contains("value.into.into()"),
        "server response conversion must use precomputed field_out_expr:\n{generated}"
    );
}
