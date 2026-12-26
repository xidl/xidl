use crate::driver::generate_from_source;
use std::collections::HashMap;

#[test]
fn go_rest_pascal_cases_alphanumeric_interface_prefixes() {
    let idl = r#"
        interface E2ePathSever {
            @get(path = "/items/{id}")
            string op_with_path(in string id);
        };
    "#;

    let files = generate_from_source("go-rest", idl, HashMap::new()).expect("generate go-rest");
    let http_file = files
        .iter()
        .find(|file| file.path().ends_with("_http.go"))
        .expect("go-rest http output");

    assert!(
        http_file
            .content()
            .contains("type E2EPathSeverOpWithPathRequest struct"),
        "expected PascalCase request struct name, got:\n{}",
        http_file.content()
    );
    assert!(
        http_file
            .content()
            .contains("type E2EPathSeverOpWithPathResponse struct"),
        "expected PascalCase response struct name, got:\n{}",
        http_file.content()
    );
}

#[test]
fn go_rest_renders_multipart_and_raw_binary_uploads() {
    let idl = r#"
        struct Meta { string author; };
        interface Uploads {
            @post(path = "/v1/files")
            @request("multipart")
            string upload_form(
                string title,
                @rename("file") sequence<octet> content,
                sequence<sequence<octet>> attachments,
                @optional Meta metadata
            );

            @post(path = "/v1/raw")
            string upload_raw(
                @header @rename("Content-Type") @optional string media_type,
                in sequence<octet> payload
            );
        };
    "#;

    let files = generate_from_source("go-rest", idl, HashMap::new()).expect("generate go-rest");
    let http_file = files
        .iter()
        .find(|file| file.path().ends_with("_http.go"))
        .expect("go-rest http output");
    let content = http_file.content();

    assert!(
        content.contains("xidlgohttp.GinRequireContentType(c, \"multipart/form-data\")"),
        "server must require multipart/form-data content type:\n{content}"
    );
    assert!(
        !content.contains("GinRequireContentType(c, \"application/octet-stream\")"),
        "raw binary server must not reject non-octet-stream media types:\n{content}"
    );
    assert!(
        content.contains("xidlgohttp.GinParseMultipart(c)"),
        "server must parse multipart form:\n{content}"
    );
    assert!(
        content.contains("multipartForm.Text(\"title\", &req.Title)"),
        "server must decode text part:\n{content}"
    );
    assert!(
        content.contains("multipartForm.Binary(\"file\", &req.Content)"),
        "server must decode renamed binary part:\n{content}"
    );
    assert!(
        content.contains("multipartForm.BinaryList(\"attachments\", &req.Attachments)"),
        "server must decode binary list part:\n{content}"
    );
    assert!(
        content.contains("multipartForm.OptionalJSON(\"metadata\", &req.Metadata)"),
        "server must decode optional JSON part:\n{content}"
    );
    assert!(
        content.contains("xidlgohttp.NewMultipartBuilder()"),
        "client must build multipart request:\n{content}"
    );
    assert!(
        content.contains("multipartBuilder.AddText(\"title\", req.Title)")
            && content.contains("multipartBuilder.AddBinary(\"file\", req.Content)")
            && content.contains("multipartBuilder.AddBinaryList(\"attachments\", req.Attachments)")
            && content.contains("multipartBuilder.AddOptionalJSON(\"metadata\", req.Metadata)"),
        "client must append all multipart fields with exact wire names:\n{content}"
    );
    assert!(
        content.contains("httpReq.Header.Set(\"Content-Type\", multipartContentType)"),
        "client must use boundary Content-Type header:\n{content}"
    );
    assert!(
        content.contains("xidlgohttp.MustCodecForMime(\"application/octet-stream\")"),
        "raw upload client must encode octet-stream body:\n{content}"
    );
    let default_ct_pos = content
        .find("httpReq.Header.Set(\"Content-Type\", \"application/octet-stream\")")
        .expect("raw upload client must set default application/octet-stream Content-Type");
    let override_ct_pos = content
        .find("if req.MediaType != nil")
        .expect("raw upload client must apply optional Content-Type header override");
    assert!(
        default_ct_pos < override_ct_pos,
        "default application/octet-stream Content-Type must precede explicit header override:\n{content}"
    );
    assert!(
        content.contains("xidlgohttp.GinDecodeBody(c, \"application/octet-stream\", &body)"),
        "raw upload server must decode octet-stream body:\n{content}"
    );
}
