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

#[test]
fn renders_multipart_upload_client_and_server_handlers() {
    let generated = generate_axum(
        r#"
        enum Visibility { PUBLIC, PRIVATE };
        struct Meta { string author; };
        typedef sequence<octet, 16> SmallFile;
        typedef sequence<SmallFile, 4> SmallBatch;
        interface Uploads {
            @post(path = "/v1/files/{bucket}")
            @request("multipart")
            string upload(
                @path string bucket,
                string title,
                Visibility visibility,
                double weight,
                @optional double score,
                sequence<double> weights,
                @optional sequence<double> opt_weights,
                sequence<string> tags,
                @rename("file") SmallFile content,
                SmallBatch attachments,
                @optional Meta meta
            );

            @post(path = "/v1/avatar")
            @request("multipart")
            string upload_avatar(@rename("avatar") sequence<octet> image);
        };
        "#,
    );
    let dense: String = generated
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .replace(",>", ">");

    assert!(
        generated.contains("MultipartData::from_request("),
        "server extractor must use MultipartData:\n{generated}"
    );
    assert!(
        dense.contains("take_text::<String>(\"title\")"),
        "server extractor must decode required text part:\n{generated}"
    );
    assert!(
        dense.contains("take_optional_text::<f64>(\"score\")"),
        "server extractor must decode optional text part:\n{generated}"
    );
    assert!(
        dense.contains("take_text_list::<Vec<String>,String>(\"tags\")"),
        "server extractor must decode text list part:\n{generated}"
    );
    assert!(
        dense.contains("take_binary::<::xidl_rust_axum::BoundedVec<u8,16>>(\"file\")"),
        "server extractor must decode renamed bounded binary part:\n{generated}"
    );
    assert!(
        dense.contains(
            "take_binary_list::<::xidl_rust_axum::BoundedVec<::xidl_rust_axum::BoundedVec<u8,16>,4>,::xidl_rust_axum::BoundedVec<u8,16>>(\"attachments\")"
        ),
        "server extractor must decode bounded binary list with exact type params:\n{generated}"
    );
    assert!(
        dense.contains("take_optional_json::<__xidl_in_Uploads::Meta>(\"meta\")"),
        "server extractor must decode optional JSON part:\n{generated}"
    );
    assert!(
        dense.contains("take_binary::<Vec<u8>>(\"avatar\")"),
        "single-param multipart must stay a named binary part:\n{generated}"
    );
    assert!(
        generated.contains("MultipartBuilder::new()"),
        "client must build multipart payload:\n{generated}"
    );
    assert!(
        dense.contains(".text(\"title\",&title)"),
        "client must append required text part:\n{generated}"
    );
    assert!(
        dense.contains(".optional_text(\"score\",score.as_ref())"),
        "client must append optional text part:\n{generated}"
    );
    assert!(
        dense.contains(".text_list(\"tags\",tags)"),
        "client must append text list part:\n{generated}"
    );
    assert!(
        dense.contains(".binary(\"file\",content)"),
        "client must append renamed binary part:\n{generated}"
    );
    assert!(
        dense.contains(".binary_list(\"attachments\",attachments)"),
        "client must append binary list part:\n{generated}"
    );
    assert!(
        dense.contains(".optional_json(\"meta\",meta.as_ref())"),
        "client must append optional json part:\n{generated}"
    );
    assert!(
        dense.contains(".binary(\"avatar\",image)"),
        "single-param multipart client must send named avatar part:\n{generated}"
    );
    assert!(
        generated.contains("if !weight.is_finite()")
            && generated.contains("weights.iter().any(|value| !value.is_finite())")
            && generated.contains("if let Some(values) = &opt_weights")
            && generated.contains("non-finite value for multipart parameter"),
        "server extractor must reject non-finite multipart floats in all shapes:\n{generated}"
    );
    assert!(
        !generated.contains("UploadsUploadRequestInBody")
            && !generated.contains("UploadsUploadAvatarRequestInBody"),
        "multipart operations should not emit unused RequestInBody structs:\n{generated}"
    );
}
