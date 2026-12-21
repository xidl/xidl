use super::super::*;
use crate::openapi::RefOr;
use crate::openapi::schema::Schema;
use xidl_parser::hir;

fn parse_spec(source: &str) -> hir::Specification {
    let typed = xidl_parser::parser::parser_text(source).expect("parse typed ast");
    xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR")
}

fn render_openapi_json_from_spec(
    spec: &hir::Specification,
) -> Result<serde_json::Value, crate::error::IdlcError> {
    let rest_hir = xidl_parser::rest_hir::project(spec).expect("project http hir");
    render_openapi_json(spec, &rest_hir, &Default::default(), OpenApiVersion::Auto)
}

fn doc_annotation(text: &str) -> hir::Annotation {
    hir::Annotation::Builtin {
        name: "doc".to_string(),
        params: Some(hir::AnnotationParams::Raw(format!("\"{}\"", text))),
    }
}

#[test]
fn schema_for_struct_applies_doc_to_fields() {
    let member = hir::Member {
        constraints: None,
        annotations: vec![doc_annotation("field doc")],
        ty: hir::TypeSpec::IntegerType(hir::IntegerType::I32),
        ident: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
            "value".to_string(),
        ))],
        default: None,
        field_id: None,
        recursive: false,
        references_deprecated: false,
    };
    let schema = schema::schema_for_struct(&[member]).expect("schema");
    let RefOr::T(Schema::Object(object)) = schema else {
        panic!("expected object schema");
    };
    let Some(prop) = object.properties.get("value") else {
        panic!("missing value property");
    };
    let RefOr::T(Schema::Object(prop_obj)) = prop else {
        panic!("expected object property schema");
    };
    assert_eq!(prop_obj.description.as_deref(), Some("field doc"));
}

#[test]
fn render_openapi_json_defaults_to_31_without_streams() {
    let spec = parse_spec(
        r#"
        interface HelloApi {
          string hello();
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");
    assert_eq!(
        doc.get("openapi"),
        Some(&serde_json::Value::String("3.1.0".to_string()))
    );
}

#[test]
fn render_openapi_json_uses_32_and_item_schema_for_streams() {
    let spec = parse_spec(
        r#"
        interface StreamApi {
          @server_stream
          @stream_codec("sse")
          string watch();

          @client_stream
          @stream_codec("ndjson")
          string upload(
            in string file_id,
            in sequence<octet> chunk
          );
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");
    assert_eq!(
        doc.get("openapi"),
        Some(&serde_json::Value::String("3.2.0".to_string()))
    );

    let server_content =
        &doc["paths"]["/watch"]["get"]["responses"]["200"]["content"]["text/event-stream"];
    assert!(server_content.get("itemSchema").is_some());
    assert!(server_content.get("schema").is_none());

    let client_content =
        &doc["paths"]["/upload"]["post"]["requestBody"]["content"]["application/x-ndjson"];
    assert!(client_content.get("itemSchema").is_some());
    assert!(client_content.get("schema").is_none());
}

#[test]
fn render_openapi_json_preserves_text_plain_content_types() {
    let spec = parse_spec(
        r#"
        interface PlainTextApi {
          @route(method="POST", path="/echo")
          string echo(in string body);
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");

    let request_content = &doc["paths"]["/echo"]["post"]["requestBody"]["content"];
    assert!(request_content.get("text/plain").is_some());
    assert!(request_content.get("application/json").is_none());
    assert_eq!(
        request_content["text/plain"]["schema"]["type"],
        serde_json::Value::String("string".to_string())
    );

    let response_content = &doc["paths"]["/echo"]["post"]["responses"]["200"]["content"];
    assert!(response_content.get("text/plain").is_some());
    assert!(response_content.get("application/json").is_none());
    assert_eq!(
        response_content["text/plain"]["schema"]["type"],
        serde_json::Value::String("string".to_string())
    );
}

#[test]
fn render_openapi_json_derives_text_plain_for_primitive_response() {
    let spec = parse_spec(
        r#"
        interface HttpService {
          @get(path = "/ip")
          string get_ip();
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");

    let response_content = &doc["paths"]["/ip"]["get"]["responses"]["200"]["content"];
    assert!(response_content.get("text/plain").is_some());
    assert!(response_content.get("application/json").is_none());
    assert_eq!(
        response_content["text/plain"]["schema"]["type"],
        serde_json::Value::String("string".to_string())
    );
}

fn responses_of(
    doc: &serde_json::Value,
    path: &str,
    verb: &str,
) -> std::collections::BTreeMap<String, serde_json::Value> {
    doc["paths"][path][verb]["responses"]
        .as_object()
        .expect("responses object")
        .iter()
        .map(|(status, response)| (status.clone(), response.clone()))
        .collect()
}

#[test]
fn render_openapi_json_emits_500_error_response_for_every_operation() {
    let spec = parse_spec(
        r#"
        interface PlainApi {
          string ping();
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");

    let responses = responses_of(&doc, "/ping", "post");
    assert!(responses.contains_key("200"));
    assert!(responses.contains_key("500"));
    assert_eq!(
        responses["500"]["content"]["application/json"]["schema"]["$ref"],
        serde_json::Value::String("#/components/schemas/Error".to_string())
    );
}

#[test]
fn render_openapi_json_emits_400_only_for_operations_with_request_contract() {
    let spec = parse_spec(
        r#"
        interface MixedApi {
          string ping();

          string echo(in string message);

          @get(path = "/search")
          string search(@query string q);
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");

    assert!(!responses_of(&doc, "/ping", "post").contains_key("400"));
    assert!(responses_of(&doc, "/echo", "post").contains_key("400"));
    assert!(responses_of(&doc, "/search", "get").contains_key("400"));
}

#[test]
fn render_openapi_json_emits_401_only_for_operations_with_security() {
    let spec = parse_spec(
        r#"
        interface SecuredApi {
          @http_basic
          string secret();

          @no_security
          string open();

          string plain();
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");

    assert!(responses_of(&doc, "/secret", "post").contains_key("401"));
    assert!(!responses_of(&doc, "/open", "post").contains_key("401"));
    assert!(!responses_of(&doc, "/plain", "post").contains_key("401"));
}

#[test]
fn render_openapi_json_tags_operations_by_interface_name() {
    let spec = parse_spec(
        r#"
        interface AlphaApi {
          string ping();
        };

        interface BetaApi {
          @get(path = "/beta")
          string fetch();
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");

    assert_eq!(
        doc["tags"],
        serde_json::json!([
            { "name": "AlphaApi" },
            { "name": "BetaApi" }
        ])
    );
    assert_eq!(
        doc["paths"]["/ping"]["post"]["tags"],
        serde_json::json!(["AlphaApi"])
    );
    assert_eq!(
        doc["paths"]["/beta"]["get"]["tags"],
        serde_json::json!(["BetaApi"])
    );
}

#[test]
fn union_tags_omit_only_the_unreferenced_discriminator_enum() {
    let source = r#"
        module demo {
            enum ShapeKind { rectangle, circle };
            struct Rect { double width; };
            struct Circle { double radius; };
            union Shape switch (ShapeKind) {
                case ShapeKind::rectangle: Rect rect;
                case ShapeKind::circle: Circle circle;
            };
            interface Shapes {
                @get(path = "/shapes") Shape get_shape();
            };
        };
    "#;
    let render =
        |source: &str| render_openapi_json_from_spec(&parse_spec(source)).expect("render union");
    let api = render(source);
    let schemas = &api["components"]["schemas"];
    assert!(schemas.get("demo.ShapeKind").is_none());
    let cases = &schemas["demo.Shape"]["oneOf"];
    for (index, tag) in ["rectangle", "circle"].into_iter().enumerate() {
        assert_eq!(
            cases[index]["properties"]["tag"]["enum"],
            serde_json::json!([tag])
        );
    }

    let with_field = render(&format!(
        "{source} struct Filter {{ demo::ShapeKind kind; }};"
    ));
    let schemas = &with_field["components"]["schemas"];
    assert_eq!(
        schemas["Filter"]["properties"]["kind"]["$ref"],
        "#/components/schemas/demo.ShapeKind"
    );
    assert_eq!(
        schemas["demo.ShapeKind"]["enum"],
        serde_json::json!(["rectangle", "circle"])
    );
}

#[test]
fn scoped_schemas_resolve_every_reference_in_its_declaration_module() {
    let spec = parse_spec(include_str!(
        "../../../../tests/openapi/http_scoped_references.idl"
    ));
    let doc = render_openapi_json_from_spec(&spec).expect("render scoped schemas");
    let schemas = &doc["components"]["schemas"];
    let fields = &schemas["models.nested.Envelope"]["properties"];
    assert_eq!(
        fields["items"]["items"]["$ref"],
        "#/components/schemas/models.Item"
    );
    assert_eq!(
        fields["by_name"]["additionalProperties"]["$ref"],
        "#/components/schemas/models.Item"
    );
    assert_eq!(fields["root"]["$ref"], "#/components/schemas/Item");
    assert_eq!(fields["alias"]["$ref"], "#/components/schemas/models.Alias");
    assert_eq!(
        schemas["models.Alias"]["$ref"],
        "#/components/schemas/models.Item"
    );
    assert_eq!(
        fields["later"]["$ref"],
        "#/components/schemas/models.nested.Later"
    );
    assert_eq!(
        schemas["models.nested.Choice"]["oneOf"][0]["properties"]["data"]["$ref"],
        "#/components/schemas/models.Item"
    );
    let response = &doc["paths"]["/scoped"]["get"]["responses"]["409"];
    assert_eq!(
        response["headers"]["X-Token"]["schema"]["$ref"],
        "#/components/schemas/models.Token"
    );
    assert_eq!(
        schemas["models.Failed"]["properties"]["item"]["$ref"],
        "#/components/schemas/models.Item"
    );

    fn check_refs(value: &serde_json::Value, document: &serde_json::Value) {
        match value {
            serde_json::Value::Object(object) => {
                if let Some(reference) = object.get("$ref").and_then(serde_json::Value::as_str) {
                    assert!(
                        document
                            .pointer(reference.strip_prefix('#').expect("local reference"))
                            .is_some(),
                        "unresolved reference: {reference}"
                    );
                }
                for value in object.values() {
                    check_refs(value, document);
                }
            }
            serde_json::Value::Array(values) => {
                for value in values {
                    check_refs(value, document);
                }
            }
            _ => {}
        }
    }
    check_refs(&doc, &doc);
}
