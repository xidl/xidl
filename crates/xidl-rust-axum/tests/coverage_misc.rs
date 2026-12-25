use std::borrow::Cow;

use http::StatusCode;
use serde::Serialize;
use xidl_rust_axum::http::{accepts_media_type, content_type_matches};
use xidl_rust_axum::{DeserializeFactory, Error, ErrorBody, SerializeFactory};

#[derive(Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct Payload {
    value: u32,
}

struct FailingSerialize;

impl Serialize for FailingSerialize {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        Err(serde::ser::Error::custom("boom"))
    }
}

#[test]
fn error_helpers_cover_message_status_and_body_paths() {
    let err = Error::message("broken");
    assert_eq!(err.http_status(), StatusCode::INTERNAL_SERVER_ERROR);

    let err = Error::from_http_response(
        StatusCode::BAD_REQUEST,
        Some(ErrorBody {
            code: 418,
            msg: Cow::Borrowed("teapot"),
        }),
    );
    assert_eq!(err.code, 418);
    assert_eq!(err.message, "teapot");

    let ok = Error::ok();
    assert_eq!(ok.http_status(), StatusCode::OK);
}

#[test]
fn serde_factories_cover_mime_getters_and_failure_paths() {
    let serializer = SerializeFactory::new("APPLICATION/JSON");
    assert_eq!(serializer.mime(), "APPLICATION/JSON");
    let err = serializer.to_vec(&FailingSerialize).unwrap_err();
    assert_eq!(err.code, 500);

    let deserializer = DeserializeFactory::new("APPLICATION/X-WWW-FORM-URLENCODED");
    assert_eq!(deserializer.mime(), "APPLICATION/X-WWW-FORM-URLENCODED");
    let err = deserializer
        .from_slice::<Payload>(b"not=valid")
        .unwrap_err();
    assert_eq!(err.code, 400);

    let err = DeserializeFactory::new("application/json")
        .from_slice::<Payload>(br#"{"value":"bad"}"#)
        .unwrap_err();
    assert_eq!(err.code, 400);
}

#[test]
fn serde_factories_reject_unsupported_mime_types() {
    let serializer = SerializeFactory::try_new("image/png").unwrap_err();
    assert_eq!(serializer.code, 415);
    let deserializer = DeserializeFactory::try_new("image/png").unwrap_err();
    assert_eq!(deserializer.code, 415);

    let serializer = SerializeFactory::new("image/png");
    assert_eq!(serializer.mime(), "image/png");
    let err = serializer.to_vec(&Payload { value: 1 }).unwrap_err();
    assert_eq!(err.code, 415);

    let deserializer = DeserializeFactory::new("image/png");
    let err = deserializer.from_slice::<Payload>(b"{}").unwrap_err();
    assert_eq!(err.code, 415);
}

#[cfg(feature = "client")]
#[test]
fn present_query_values_preserve_empty_strings_and_repeated_elements() {
    #[derive(Debug, serde::Deserialize, PartialEq)]
    struct Query {
        #[serde(default, deserialize_with = "DeserializeFactory::deserialize_present")]
        term: Option<String>,
        #[serde(default, deserialize_with = "DeserializeFactory::deserialize_present")]
        labels: Option<Vec<String>>,
    }
    for (wire, term, labels) in [
        ("", None, None),
        ("term=&labels=", Some(""), Some(vec![""])),
        (
            "term=a%26b&labels=first&labels=first",
            Some("a&b"),
            Some(vec!["first", "first"]),
        ),
    ] {
        assert_eq!(
            xidl_rust_axum::serde_html_form::from_str::<Query>(wire).unwrap(),
            Query {
                term: term.map(str::to_owned),
                labels: labels.map(|values| values.into_iter().map(str::to_owned).collect()),
            }
        );
    }
    assert!(xidl_rust_axum::serde_html_form::from_str::<Query>("term=one&term=two").is_err());
}

#[test]
fn http_helpers_cover_invalid_expected_and_invalid_content_type() {
    let headers = http::HeaderMap::new();
    assert!(!accepts_media_type(&headers, "invalid"));
    assert!(!accepts_media_type(&headers, "applicationjson"));

    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_bytes(b"\xff").unwrap(),
    );
    assert!(!content_type_matches(&headers, "application/json"));
    assert!(!content_type_matches(
        &http::HeaderMap::new(),
        "application/json"
    ));
}
