use super::{
    DEPRECATION_AFTER_HEADER, DEPRECATION_HEADER, DEPRECATION_SINCE_HEADER, EXCEPTION_STATUS_RANGE,
    MIME_EVENT_STREAM, MIME_FORM_URLENCODED, MIME_JSON, MIME_MSGPACK, MIME_MULTIPART_FORM_DATA,
    MIME_NDJSON, MIME_OCTET_STREAM, MIME_TEXT_PLAIN,
};
use crate::canonical_media_type;

#[test]
fn protocol_constants_and_media_type_normalization() {
    assert_eq!(MIME_JSON, "application/json");
    assert_eq!(MIME_FORM_URLENCODED, "application/x-www-form-urlencoded");
    assert_eq!(MIME_MULTIPART_FORM_DATA, "multipart/form-data");
    assert_eq!(MIME_MSGPACK, "application/msgpack");
    assert_eq!(MIME_OCTET_STREAM, "application/octet-stream");
    assert_eq!(MIME_TEXT_PLAIN, "text/plain");
    assert_eq!(MIME_EVENT_STREAM, "text/event-stream");
    assert_eq!(MIME_NDJSON, "application/x-ndjson");
    assert!(!EXCEPTION_STATUS_RANGE.contains(&299));
    assert!(EXCEPTION_STATUS_RANGE.contains(&300));
    assert!(EXCEPTION_STATUS_RANGE.contains(&599));
    assert!(!EXCEPTION_STATUS_RANGE.contains(&600));
    assert!(!EXCEPTION_STATUS_RANGE.contains(&200));
    assert_eq!(DEPRECATION_HEADER, "x-api-deprecated");
    assert_eq!(DEPRECATION_SINCE_HEADER, "x-api-deprecated-since");
    assert_eq!(DEPRECATION_AFTER_HEADER, "x-api-deprecated-from");

    assert_eq!(
        canonical_media_type("Application/JSON; charset=utf-8"),
        MIME_JSON
    );
    assert_eq!(
        canonical_media_type("Application/JSON; charset=utf-8; v=1"),
        MIME_JSON
    );
    assert_eq!(canonical_media_type("  text/plain "), MIME_TEXT_PLAIN);
    assert_eq!(canonical_media_type(""), "");
    assert_eq!(canonical_media_type(" ; charset=utf-8"), "");
}
