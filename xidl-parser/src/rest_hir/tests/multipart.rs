use super::parse;
use crate::rest_hir::{HttpBodyCodec, HttpMultipartPartKind, HttpRequestBodyShape, project};

#[test]
fn projects_multipart_request_with_mixed_and_single_part_shapes() {
    let spec = parse(
        r#"
            enum Visibility {
                PUBLIC,
                PRIVATE
            };
            struct FileMeta {
                string author;
            };
            union Extra switch (long) {
                case 1: string note;
            };
            typedef sequence<octet, 16> FileBytes;
            typedef sequence<FileBytes, 4> FileBatch;
            typedef Visibility AccessLevel;

            interface Uploads {
                @post(path = "/v1/files")
                @request("multipart")
                string upload_mixed(
                    string title,
                    @optional uint32 priority,
                    AccessLevel visibility,
                    sequence<string> tags,
                    sequence<AccessLevel> levels,
                    @rename("file") FileBytes content,
                    FileBatch attachments,
                    @optional FileMeta metadata,
                    map<string, long> attrs,
                    Extra extra
                );

                @post(path = "/v1/avatar")
                @request(format = "multipart")
                string upload_single(@rename("avatar") sequence<octet> image);

                @post(path = "/v1/ping/{id}")
                @request("multipart")
                void ping(@path string id);
            };

            @request("multipart")
            interface InheritedMultipart {
                @post(path = "/v1/inherited")
                void submit(sequence<octet, 8> data);
            };
        "#,
    );
    let doc = project(&spec).expect("project multipart rest hir");
    let mixed = &doc.interfaces[0].operations[0];
    assert_eq!(
        mixed.http.request.body.content_type.as_deref(),
        Some(xidl_http::MIME_MULTIPART_FORM_DATA)
    );
    assert_eq!(
        mixed.http.request.body.codec,
        Some(HttpBodyCodec::Multipart)
    );
    assert!(mixed.http.request.body.is_multipart());
    let HttpRequestBodyShape::Object { fields } = &mixed.http.request.body.shape else {
        panic!("expected object shape for multipart request");
    };
    let summary: Vec<(&str, &str, bool, HttpMultipartPartKind)> = fields
        .iter()
        .map(|field| {
            (
                field.field_name.as_str(),
                field.source_param.as_str(),
                field.optional,
                field.resolved_multipart_kind(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("title", "title", false, HttpMultipartPartKind::Text),
            ("priority", "priority", true, HttpMultipartPartKind::Text),
            (
                "visibility",
                "visibility",
                false,
                HttpMultipartPartKind::Text
            ),
            ("tags", "tags", false, HttpMultipartPartKind::TextList),
            ("levels", "levels", false, HttpMultipartPartKind::TextList),
            ("file", "content", false, HttpMultipartPartKind::Binary),
            (
                "attachments",
                "attachments",
                false,
                HttpMultipartPartKind::BinaryList
            ),
            ("metadata", "metadata", true, HttpMultipartPartKind::Json),
            ("attrs", "attrs", false, HttpMultipartPartKind::Json),
            ("extra", "extra", false, HttpMultipartPartKind::Json),
        ]
    );
    assert_eq!(HttpMultipartPartKind::Binary.as_str(), "binary");
    assert_eq!(HttpMultipartPartKind::BinaryList.as_str(), "binary_list");
    assert_eq!(HttpMultipartPartKind::Text.as_str(), "text");
    assert_eq!(HttpMultipartPartKind::TextList.as_str(), "text_list");
    assert_eq!(HttpMultipartPartKind::Json.as_str(), "json");
    assert_eq!(
        HttpMultipartPartKind::Binary.content_type(),
        xidl_http::MIME_OCTET_STREAM
    );
    assert_eq!(
        HttpMultipartPartKind::BinaryList.content_type(),
        xidl_http::MIME_OCTET_STREAM
    );
    assert_eq!(
        HttpMultipartPartKind::Text.content_type(),
        xidl_http::MIME_TEXT_PLAIN
    );
    assert_eq!(
        HttpMultipartPartKind::TextList.content_type(),
        xidl_http::MIME_TEXT_PLAIN
    );
    assert_eq!(
        HttpMultipartPartKind::Json.content_type(),
        xidl_http::MIME_JSON
    );

    let single = &doc.interfaces[0].operations[1];
    assert_eq!(
        single.http.request.body.content_type.as_deref(),
        Some(xidl_http::MIME_MULTIPART_FORM_DATA)
    );
    assert_eq!(
        single.http.request.body.codec,
        Some(HttpBodyCodec::Multipart)
    );
    let HttpRequestBodyShape::Object { fields } = &single.http.request.body.shape else {
        panic!("single multipart parameter must stay an object with named field");
    };
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].field_name, "avatar");
    assert_eq!(fields[0].source_param, "image");
    assert!(!fields[0].optional);
    assert_eq!(
        fields[0].resolved_multipart_kind(),
        HttpMultipartPartKind::Binary
    );

    let ping = &doc.interfaces[0].operations[2];
    assert!(matches!(
        ping.http.request.body.shape,
        HttpRequestBodyShape::Empty
    ));

    let inherited = &doc.interfaces[1].operations[0];
    assert!(inherited.http.request.body.is_multipart());
    let HttpRequestBodyShape::Object { fields } = &inherited.http.request.body.shape else {
        panic!("interface-level @request(\"multipart\") must project object shape");
    };
    assert_eq!(fields.len(), 1);
    assert_eq!(
        fields[0].resolved_multipart_kind(),
        HttpMultipartPartKind::Binary
    );
}

#[test]
fn rejects_invalid_multipart_combinations() {
    let response_multipart = parse(
        r#"
            interface BadResponse {
                @get(path = "/file")
                @response("multipart")
                string read();
            };
        "#,
    );
    let err = project(&response_multipart).expect_err("response multipart must fail");
    assert!(
        err.to_string()
            .contains("unsupported @response(\"multipart\") format"),
        "unexpected error: {err}"
    );

    let flattened = parse(
        r#"
            struct Form { string title; };
            interface BadFlatten {
                @post(path = "/upload")
                @request("multipart")
                void upload(@flatten Form form);
            };
        "#,
    );
    let err = project(&flattened).expect_err("flatten multipart must fail");
    assert!(
        err.to_string()
            .contains("@request(\"multipart\") does not support @flatten"),
        "unexpected error: {err}"
    );

    let client_streamed = parse(
        r#"
            interface BadClientStream {
                @client_stream
                @post(path = "/upload")
                @request("multipart")
                void upload(in sequence<octet> chunk);
            };
        "#,
    );
    let err = project(&client_streamed).expect_err("client stream multipart must fail");
    assert!(
        err.to_string()
            .contains("@request(\"multipart\") cannot be combined with streaming"),
        "unexpected error: {err}"
    );

    let bidi_streamed = parse(
        r#"
            interface BadBidiStream {
                @bidi_stream
                @get(path = "/upload")
                @request("multipart")
                string upload(in string chunk);
            };
        "#,
    );
    let err = project(&bidi_streamed).expect_err("bidi stream multipart must fail");
    assert!(
        err.to_string()
            .contains("@request(\"multipart\") cannot be combined with streaming"),
        "unexpected error: {err}"
    );
}
