use super::*;
#[cfg(feature = "router")]
use axum_extra::headers::Header;

#[test]
fn bearer_header_new_and_from_header_work_without_router_feature() {
    let header: crate::BearerHeader = crate::BearerHeader::new("token-123");
    assert_eq!(header.token(), "token-123");
    let auth: crate::BearerAuth = crate::BearerAuth::from_header(header);
    assert_eq!(auth.token, "token-123");

    let empty = BearerHeader::new("");
    assert_eq!(empty.token(), "");
    assert_eq!(BearerAuth::from_header(empty).token, "");
}

#[cfg(feature = "router")]
#[test]
fn bearer_header_decode_accepts_case_insensitive_scheme() {
    let value = HeaderValue::from_static("bearer token-123");
    let header = BearerHeader::decode(&mut std::iter::once(&value)).unwrap();
    assert_eq!(header.token(), "token-123");
    assert_eq!(BearerAuth::from_header(header).token, "token-123");
}

#[cfg(feature = "router")]
#[test]
fn bearer_header_decode_rejects_wrong_scheme() {
    let value = HeaderValue::from_static("Basic token");
    assert!(BearerHeader::decode(&mut std::iter::once(&value)).is_err());
}

#[cfg(feature = "router")]
#[test]
fn bearer_header_decode_handles_boundaries_and_invalid_inputs() {
    assert_eq!(BearerHeader::name(), &http::header::AUTHORIZATION);
    assert!(BearerHeader::decode(&mut std::iter::empty()).is_err());

    let non_utf8 = HeaderValue::from_bytes(b"\xff\xfe").unwrap();
    assert!(BearerHeader::decode(&mut std::iter::once(&non_utf8)).is_err());

    let blank = HeaderValue::from_static("   ");
    assert!(BearerHeader::decode(&mut std::iter::once(&blank)).is_err());

    let bare = HeaderValue::from_static("Bearer");
    assert_eq!(
        BearerHeader::decode(&mut std::iter::once(&bare))
            .unwrap()
            .token(),
        ""
    );

    let padded = HeaderValue::from_static("  Bearer   tok-1  ");
    assert_eq!(
        BearerHeader::decode(&mut std::iter::once(&padded))
            .unwrap()
            .token(),
        "tok-1"
    );
}

#[cfg(feature = "router")]
#[test]
fn bearer_header_encode_handles_empty_non_empty_and_invalid_tokens() {
    let mut encoded = Vec::new();
    BearerHeader::new("").encode(&mut encoded);
    assert_eq!(encoded.len(), 1);
    assert_eq!(encoded[0].to_str().unwrap(), "Bearer");

    let mut encoded = Vec::new();
    BearerHeader::new("token-123").encode(&mut encoded);
    assert_eq!(encoded.len(), 1);
    assert_eq!(encoded[0].to_str().unwrap(), "Bearer token-123");

    let mut invalid_encoded = Vec::new();
    BearerHeader::new("bad\ntoken").encode(&mut invalid_encoded);
    assert!(invalid_encoded.is_empty());
}
