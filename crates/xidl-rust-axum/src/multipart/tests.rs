use super::MultipartBuilder;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FileMeta {
    author: String,
    tags: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Visibility {
    Public,
    Private,
}

#[test]
fn multipart_builder_handles_all_part_kinds_and_avoids_boundary_collision() {
    let payload_with_boundary = b"contains xidl-multipart-boundary-0 inside\x00\xff".to_vec();
    let meta = FileMeta {
        author: "alice".to_string(),
        tags: vec!["doc".to_string()],
    };
    let (content_type, body) = MultipartBuilder::new()
        .text("title", &"report")
        .unwrap()
        .optional_text("note", Some(&"urgent"))
        .unwrap()
        .optional_text::<String>("skipped", None)
        .unwrap()
        .text_list("labels", ["a", "b"])
        .unwrap()
        .optional_text_list("opt_labels", Some(["c"]))
        .unwrap()
        .optional_text_list::<Vec<String>, String>("no_labels", None)
        .unwrap()
        .binary("file\"name\r\n", &payload_with_boundary)
        .optional_binary("opt_file", Some(b"ok".as_slice()))
        .optional_binary::<Vec<u8>>("no_file", None)
        .binary_list("attachments", [b"one".as_slice(), b"two".as_slice()])
        .optional_binary_list("opt_attachments", Some([b"three".as_slice()]))
        .optional_binary_list::<Vec<Vec<u8>>, Vec<u8>>("no_attachments", None)
        .json("meta", &meta)
        .unwrap()
        .optional_json("opt_meta", Some(&meta))
        .unwrap()
        .optional_json::<FileMeta>("no_meta", None)
        .unwrap()
        .finish();

    let boundary = content_type
        .strip_prefix("multipart/form-data; boundary=")
        .expect("multipart boundary header");
    assert!(
        !payload_with_boundary
            .windows(boundary.len())
            .any(|window| window == boundary.as_bytes()),
        "chosen boundary must not collide with payload bytes"
    );
    assert!(
        body.windows(payload_with_boundary.len())
            .any(|window| window == payload_with_boundary.as_slice()),
        "raw payload bytes including NUL and 0xFF must appear verbatim"
    );
    let closing = format!("--{boundary}--\r\n");
    assert!(body.ends_with(closing.as_bytes()));

    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("name=\"file%22name%0D%0A\""));
    assert!(text.contains("name=\"title\"\r\n\r\nreport"));
    assert!(text.contains("name=\"note\"\r\n\r\nurgent"));
    assert!(text.contains("name=\"labels\"\r\n\r\na"));
    assert!(text.contains("name=\"labels\"\r\n\r\nb"));
    assert!(text.contains("name=\"opt_labels\"\r\n\r\nc"));
    assert!(text.contains("name=\"opt_file\"; filename=\"opt_file\""));
    assert!(text.contains("name=\"attachments\"; filename=\"attachments\""));
    assert!(text.contains("name=\"opt_attachments\"; filename=\"opt_attachments\""));
    assert!(text.contains("Content-Type: application/octet-stream"));
    assert!(text.contains("Content-Type: application/json"));
    assert!(text.contains("name=\"opt_meta\""));
    assert!(!text.contains("skipped"));
    assert!(!text.contains("no_labels"));
    assert!(!text.contains("no_file"));
    assert!(!text.contains("no_attachments"));
    assert!(!text.contains("no_meta"));
}

#[cfg(feature = "router")]
#[tokio::test]
async fn multipart_data_roundtrips_all_part_kinds_and_colliding_payloads() {
    use super::MultipartData;
    use crate::BoundedVec;
    use axum::body::Body;
    use axum::extract::Request;
    use http::header;

    let colliding = b"prefix --xidl-multipart-boundary-0 suffix\x00\xff".to_vec();
    let meta = FileMeta {
        author: "bob".to_string(),
        tags: vec!["x".to_string(), "y".to_string()],
    };
    let (content_type, body) = MultipartBuilder::new()
        .text("title", &"guide")
        .unwrap()
        .text("empty_text", &"")
        .unwrap()
        .text("count", &42u32)
        .unwrap()
        .text("visibility", &Visibility::Private)
        .unwrap()
        .optional_text("note", Some(&"memo"))
        .unwrap()
        .text_list("tags", ["alpha", "beta"])
        .unwrap()
        .optional_text_list("opt_tags", Some(["gamma"]))
        .unwrap()
        .binary("file", &colliding)
        .binary("empty_bin", b"".as_slice())
        .optional_binary("thumb", Some(b"png".as_slice()))
        .binary_list("files", [b"f1".as_slice(), b"f2".as_slice()])
        .optional_binary_list("extra_files", Some([b"f3".as_slice()]))
        .json("meta", &meta)
        .unwrap()
        .optional_json("opt_meta", Some(&meta))
        .unwrap()
        .finish();

    let req = Request::builder()
        .method("POST")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let mut data = MultipartData::from_request(req, &()).await.unwrap();

    assert_eq!(data.take_text::<String>("title").unwrap(), "guide");
    assert_eq!(data.take_text::<String>("empty_text").unwrap(), "");
    assert_eq!(data.take_text::<u32>("count").unwrap(), 42);
    assert_eq!(
        data.take_text::<Visibility>("visibility").unwrap(),
        Visibility::Private
    );
    assert_eq!(
        data.take_optional_text::<String>("note")
            .unwrap()
            .as_deref(),
        Some("memo")
    );
    assert_eq!(
        data.take_optional_text::<String>("missing_text").unwrap(),
        None
    );
    assert_eq!(
        data.take_text_list::<Vec<String>, String>("tags").unwrap(),
        vec!["alpha".to_string(), "beta".to_string()]
    );
    assert_eq!(
        data.take_text_list::<Vec<String>, String>("absent_tags")
            .unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        data.take_optional_text_list::<Vec<String>, String>("opt_tags")
            .unwrap(),
        Some(vec!["gamma".to_string()])
    );
    assert_eq!(
        data.take_optional_text_list::<Vec<String>, String>("missing_tags")
            .unwrap(),
        None
    );
    assert_eq!(data.take_binary::<Vec<u8>>("file").unwrap(), colliding);
    assert_eq!(data.take_binary::<Vec<u8>>("empty_bin").unwrap(), b"");
    assert_eq!(
        data.take_optional_binary::<BoundedVec<u8, 4>>("thumb")
            .unwrap()
            .map(BoundedVec::into_inner),
        Some(b"png".to_vec())
    );
    assert_eq!(
        data.take_optional_binary::<Vec<u8>>("missing_bin").unwrap(),
        None
    );
    assert_eq!(
        data.take_binary_list::<Vec<Vec<u8>>, Vec<u8>>("files")
            .unwrap(),
        vec![b"f1".to_vec(), b"f2".to_vec()]
    );
    assert_eq!(
        data.take_binary_list::<Vec<Vec<u8>>, Vec<u8>>("absent_files")
            .unwrap(),
        Vec::<Vec<u8>>::new()
    );
    assert_eq!(
        data.take_optional_binary_list::<Vec<Vec<u8>>, Vec<u8>>("extra_files")
            .unwrap(),
        Some(vec![b"f3".to_vec()])
    );
    assert_eq!(
        data.take_optional_binary_list::<Vec<Vec<u8>>, Vec<u8>>("missing_files")
            .unwrap(),
        None
    );
    assert_eq!(data.take_json::<FileMeta>("meta").unwrap(), meta);
    assert_eq!(
        data.take_optional_json::<FileMeta>("opt_meta").unwrap(),
        Some(meta)
    );
    assert_eq!(
        data.take_optional_json::<FileMeta>("missing_json").unwrap(),
        None
    );
}

#[cfg(feature = "router")]
#[tokio::test]
async fn multipart_data_rejects_invalid_headers_bodies_duplicates_and_bounds() {
    use super::MultipartData;
    use crate::BoundedVec;
    use axum::body::Body;
    use axum::extract::Request;
    use http::header;

    let missing_ct = Request::builder()
        .method("POST")
        .body(Body::from("x"))
        .unwrap();
    assert_eq!(
        MultipartData::from_request(missing_ct, &())
            .await
            .unwrap_err()
            .code,
        415
    );

    let wrong_ct = Request::builder()
        .method("POST")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(
        MultipartData::from_request(wrong_ct, &())
            .await
            .unwrap_err()
            .code,
        415
    );

    let malformed = Request::builder()
        .method("POST")
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=abc")
        .body(Body::from("--abc\r\nnot-closed"))
        .unwrap();
    assert_eq!(
        MultipartData::from_request(malformed, &())
            .await
            .unwrap_err()
            .code,
        400
    );

    let (content_type, body) = MultipartBuilder::new()
        .text("dup", &"a")
        .unwrap()
        .text("dup", &"b")
        .unwrap()
        .text("dup_opt", &"a")
        .unwrap()
        .text("dup_opt", &"b")
        .unwrap()
        .binary("big", b"12345")
        .binary("bad_utf8", [0xffu8, 0xfe])
        .text_list("bad_nums", ["1", "nope"])
        .unwrap()
        .text("bad_json", &"{oops")
        .unwrap()
        .binary_list("too_many", [b"a".as_slice(), b"b".as_slice()])
        .binary_list("big_item", [b"ok".as_slice(), b"toolong".as_slice()])
        .finish();
    let req = Request::builder()
        .method("POST")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let mut data = MultipartData::from_request(req, &()).await.unwrap();

    let missing_err = data.take_text::<String>("missing").unwrap_err();
    assert_eq!(missing_err.code, 400);
    assert!(
        missing_err
            .message
            .contains("missing multipart field 'missing'")
    );

    let dup_err = data.take_text::<String>("dup").unwrap_err();
    assert_eq!(dup_err.code, 400);
    assert!(dup_err.message.contains("duplicate multipart field 'dup'"));

    let dup_opt_err = data.take_optional_text::<String>("dup_opt").unwrap_err();
    assert_eq!(dup_opt_err.code, 400);
    assert!(
        dup_opt_err
            .message
            .contains("duplicate multipart field 'dup_opt'")
    );

    let big_err = data.take_binary::<BoundedVec<u8, 3>>("big").unwrap_err();
    assert_eq!(big_err.code, 400);
    assert!(big_err.message.contains("invalid binary"));

    let utf8_err = data.take_text::<String>("bad_utf8").unwrap_err();
    assert_eq!(utf8_err.code, 400);
    assert!(utf8_err.message.contains("multipart field 'bad_utf8'"));

    let nums_err = data
        .take_text_list::<Vec<u32>, u32>("bad_nums")
        .unwrap_err();
    assert_eq!(nums_err.code, 400);
    assert!(nums_err.message.contains("multipart field 'bad_nums'"));

    let json_err = data.take_json::<FileMeta>("bad_json").unwrap_err();
    assert_eq!(json_err.code, 400);
    assert!(json_err.message.contains("multipart field 'bad_json'"));

    let list_err = data
        .take_binary_list::<BoundedVec<Vec<u8>, 1>, Vec<u8>>("too_many")
        .unwrap_err();
    assert_eq!(list_err.code, 400);
    assert!(list_err.message.contains("invalid list"));

    let item_err = data
        .take_binary_list::<Vec<BoundedVec<u8, 2>>, BoundedVec<u8, 2>>("big_item")
        .unwrap_err();
    assert_eq!(item_err.code, 400);
    assert!(item_err.message.contains("invalid binary"));
}
