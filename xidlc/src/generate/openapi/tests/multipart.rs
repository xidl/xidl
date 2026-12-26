use super::super::*;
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

#[test]
fn render_openapi_json_emits_multipart_and_binary_upload_schemas() {
    let spec = parse_spec(
        r#"
        struct Meta {
          string author;
        };
        typedef sequence<octet, 16> SmallFile;
        typedef sequence<SmallFile, 4> FileBatch;
        interface UploadApi {
          @post(path = "/v1/files")
          @request("multipart")
          string upload_bundle(
            string title,
            sequence<string> tags,
            @rename("file") SmallFile content,
            FileBatch attachments,
            @optional Meta metadata
          );

          @post(path = "/v1/avatar")
          @request("multipart")
          string upload_avatar(
            @rename("avatar") sequence<octet> image
          );

          @post(path = "/v1/raw")
          string upload_raw(
            in sequence<octet> payload
          );
        };
        "#,
    );
    let doc = render_openapi_json_from_spec(&spec).expect("render openapi json");

    let multipart =
        &doc["paths"]["/v1/files"]["post"]["requestBody"]["content"]["multipart/form-data"];
    assert_eq!(multipart["schema"]["type"], "object");
    assert_eq!(
        multipart["schema"]["required"],
        serde_json::json!(["title", "tags", "file", "attachments"])
    );
    assert_eq!(multipart["schema"]["properties"]["file"]["type"], "string");
    assert_eq!(
        multipart["schema"]["properties"]["file"]["format"],
        "binary"
    );
    assert_eq!(
        multipart["schema"]["properties"]["attachments"]["type"],
        "array"
    );
    assert_eq!(
        multipart["schema"]["properties"]["attachments"]["maxItems"],
        4
    );
    assert_eq!(
        multipart["schema"]["properties"]["attachments"]["items"]["type"],
        "string"
    );
    assert_eq!(
        multipart["schema"]["properties"]["attachments"]["items"]["format"],
        "binary"
    );
    assert_eq!(
        multipart["schema"]["properties"]["metadata"]["$ref"],
        "#/components/schemas/Meta"
    );
    assert_eq!(
        multipart["encoding"]["file"]["contentType"],
        "application/octet-stream"
    );
    assert_eq!(
        multipart["encoding"]["attachments"]["contentType"],
        "application/octet-stream"
    );
    assert_eq!(multipart["encoding"]["title"]["contentType"], "text/plain");
    assert_eq!(multipart["encoding"]["tags"]["contentType"], "text/plain");
    assert_eq!(
        multipart["encoding"]["metadata"]["contentType"],
        "application/json"
    );

    let avatar =
        &doc["paths"]["/v1/avatar"]["post"]["requestBody"]["content"]["multipart/form-data"];
    assert_eq!(avatar["schema"]["type"], "object");
    assert_eq!(avatar["schema"]["required"], serde_json::json!(["avatar"]));
    assert_eq!(
        avatar["schema"]["properties"]["avatar"],
        serde_json::json!({ "type": "string", "format": "binary" })
    );
    assert_eq!(
        avatar["encoding"]["avatar"]["contentType"],
        "application/octet-stream"
    );

    let raw =
        &doc["paths"]["/v1/raw"]["post"]["requestBody"]["content"]["application/octet-stream"];
    assert_eq!(raw["schema"]["type"], "string");
    assert_eq!(raw["schema"]["format"], "binary");
}
