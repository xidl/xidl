use super::super::*;
use xidl_parser::hir;

fn parse_spec(source: &str) -> hir::Specification {
    let typed = xidl_parser::parser::parser_text(source).expect("parse typed ast");
    xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR")
}

fn render_openapi_json_from_spec(
    spec: &hir::Specification,
) -> Result<serde_json::Value, crate::error::IdlcError> {
    let rest_hir = xidl_parser::rest_hir::project(spec)?;
    render_openapi_json(spec, &rest_hir, &Default::default(), OpenApiVersion::Auto)
}

#[test]
fn render_openapi_json_rejects_invalid_stream_codec() {
    let spec = parse_spec(
        r#"
        interface StreamApi {
          @server_stream
          @stream_codec("yaml")
          string watch();
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&spec).expect_err("invalid stream codec should fail");
    assert!(
        error
            .to_string()
            .contains("unsupported @stream_codec value")
    );
}

#[test]
fn render_openapi_json_rejects_invalid_stream_method() {
    let spec = parse_spec(
        r#"
        interface StreamApi {
          @server_stream
          @stream_codec("sse")
          @post(path = "/watch")
          string watch();
        };
        "#,
    );
    let error =
        render_openapi_json_from_spec(&spec).expect_err("invalid stream method should fail");
    assert!(
        error
            .to_string()
            .contains("@server_stream method 'watch' must use GET")
    );
}

#[test]
fn render_openapi_json_rejects_duplicate_security_annotations() {
    let spec = parse_spec(
        r#"
        interface SecurityApi {
          @http_basic
          @http_basic
          @get(path = "/reports")
          string list_reports();
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&spec)
        .expect_err("duplicate security annotations should fail");
    assert!(
        error
            .to_string()
            .contains("duplicate @http_basic annotation")
    );
}

#[test]
fn render_openapi_json_rejects_conflicting_no_security_annotations() {
    let spec = parse_spec(
        r#"
        interface SecurityApi {
          @no_security
          @http_bearer
          @get(path = "/reports")
          string list_reports();
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&spec)
        .expect_err("conflicting security annotations should fail");
    assert!(
        error
            .to_string()
            .contains("@no_security cannot be combined with other security annotations")
    );
}

#[test]
fn render_openapi_json_rejects_conflicting_param_sources() {
    let spec = parse_spec(
        r#"
        interface HttpApi {
          @get(path = "/users/{id}")
          string get_user(
            @path @rename("id") @query @rename("user_id") string id
          );
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&spec)
        .expect_err("conflicting parameter sources should fail");
    assert!(error.to_string().contains("conflicting source annotations"));
}

#[test]
fn render_openapi_json_rejects_missing_query_template_binding() {
    let spec = parse_spec(
        r#"
        interface HttpApi {
          @get(path = "/users/{id}{?lang,region}")
          string get_user(
            @path @rename("id") string id,
            @query @rename("lang") string lang
          );
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&spec)
        .expect_err("missing query template binding should fail");
    assert!(
        error.to_string().contains(
            "query template variable 'region' has no matching request-side query parameter"
        )
    );
}

#[test]
fn render_openapi_json_hints_missing_path_annotation_for_renamed_parameter() {
    let spec = parse_spec(
        r#"
        interface HttpApi {
          @get(path = "/messages/{message_id}")
          string read(@rename("message_id") string id);
        };
        "#,
    );
    let message = xidl_parser::rest_hir::project(&spec)
        .expect_err("missing @path annotation should fail")
        .to_string();
    assert!(message.contains("uses @rename(\"message_id\") but is not annotated with @path"));
    assert!(message.contains("@path @rename(\"message_id\") string id"));
}

#[test]
fn render_openapi_json_rejects_duplicate_route_bindings() {
    let spec = parse_spec(
        r#"
        interface HttpApi {
          @get(path = "/users/{id}")
          string get_user(@path @rename("id") string id);

          @get(path = "/users/{id}")
          string fetch_user(@path @rename("id") string id);
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&spec)
        .expect_err("duplicate route binding should fail projection");
    assert!(error.to_string().contains("duplicate HTTP route binding"));
}

#[test]
fn render_openapi_json_rejects_additional_invalid_security_annotations() {
    let duplicate_bearer = parse_spec(
        r#"
        interface SecurityApi {
          @http_bearer
          @http_bearer
          @get(path = "/reports")
          string list_reports();
        };
        "#,
    );
    let error =
        render_openapi_json_from_spec(&duplicate_bearer).expect_err("duplicate bearer should fail");
    assert!(
        error
            .to_string()
            .contains("duplicate @http_bearer annotation")
    );

    let missing_name = parse_spec(
        r#"
        interface SecurityApi {
          @api_key(in = "header")
          @get(path = "/reports")
          string list_reports();
        };
        "#,
    );
    let error =
        render_openapi_json_from_spec(&missing_name).expect_err("api key missing name should fail");
    assert!(
        error
            .to_string()
            .contains("@api_key requires non-empty name=...")
    );

    let invalid_location = parse_spec(
        r#"
        interface SecurityApi {
          @api_key(in = "body", name = "auth")
          @get(path = "/reports")
          string list_reports();
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&invalid_location)
        .expect_err("api key invalid location should fail");
    assert!(
        error
            .to_string()
            .contains("must be one of header|query|cookie")
    );
}

#[test]
fn render_openapi_json_rejects_additional_invalid_stream_shapes() {
    let mutually_exclusive = parse_spec(
        r#"
        interface StreamApi {
          @server_stream
          @client_stream
          @stream_codec("ndjson")
          @post(path = "/events")
          string exchange(string payload);
        };
        "#,
    );
    let error = render_openapi_json_from_spec(&mutually_exclusive)
        .expect_err("mutually exclusive stream annotations should fail");
    assert!(error.to_string().contains("mutually exclusive"));

    let client_sse = parse_spec(
        r#"
        interface StreamApi {
          @client_stream
          @stream_codec("sse")
          @post(path = "/upload")
          string upload(sequence<octet> chunk);
        };
        "#,
    );
    let error =
        render_openapi_json_from_spec(&client_sse).expect_err("client stream sse should fail");
    assert!(
        error
            .to_string()
            .contains("supports only NDJSON for @client_stream methods")
            || error.to_string().contains("requires @server_stream")
    );
}

#[test]
fn unresolved_schema_types_report_the_declaration_scope() {
    let spec = parse_spec("module models { struct Envelope { Missing value; }; };");
    let error = render_openapi_json_from_spec(&spec).expect_err("missing schema type");
    assert!(
        error
            .to_string()
            .contains("OpenAPI type 'Missing' does not resolve in scope 'models'")
    );
}

#[test]
fn undeclared_foreign_types_do_not_become_dangling_local_references() {
    // These Rust-only types have no OpenAPI schema declarations. The old snapshot
    // accepted references to missing components; keep this as an error regression.
    let spec = parse_spec(include_str!("undeclared_types.idl"));
    let error = render_openapi_json_from_spec(&spec).expect_err("undeclared foreign schema");
    assert!(
        error
            .to_string()
            .contains("OpenAPI type 'xidl_parser::hir::Specification' does not resolve")
    );
}
