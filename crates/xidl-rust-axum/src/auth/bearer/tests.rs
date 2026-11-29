use super::*;
#[cfg(feature = "router")]
use axum_extra::headers::Header;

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
fn bearer_header_encode_omits_space_for_empty_token() {
    let mut encoded = Vec::new();
    BearerHeader {
        token: String::new(),
    }
    .encode(&mut encoded);
    assert_eq!(encoded[0].to_str().unwrap(), "Bearer");
}
