#![cfg(feature = "client")]

use reqwest::header::{COOKIE, HeaderMap, HeaderValue};
use xidl_rust_axum::auth::basic::BasicAuth;
use xidl_rust_axum::{ApiKeyAuth, ApiKeyLocation, Client, ClientAuth, ClientAuthRequirement};

fn sample_auth() -> ClientAuth {
    ClientAuth {
        basic: Some(BasicAuth {
            username: "alice".to_string(),
            password: None,
        }),
        bearer: Some("bearer-token".to_string()),
        api_keys: vec![
            ApiKeyAuth {
                location: ApiKeyLocation::Header,
                name: "x-api-key".to_string(),
                value: "header-secret".to_string(),
            },
            ApiKeyAuth {
                location: ApiKeyLocation::Cookie,
                name: "session".to_string(),
                value: "cookie-secret".to_string(),
            },
            ApiKeyAuth {
                location: ApiKeyLocation::Query,
                name: "api_key".to_string(),
                value: "query-secret".to_string(),
            },
        ],
    }
}

#[test]
fn constructors_and_accessors_preserve_state() {
    let http = reqwest::Client::new();
    let auth = sample_auth();

    let client = Client::with_http("https://example.com/base", http.clone());
    assert_eq!(client.base_url(), "https://example.com/base");
    assert!(client.auth().is_none());

    let client = Client::with_http_and_auth("https://example.com/base", http, auth);
    assert_eq!(client.base_url(), "https://example.com/base");
    let stored = client.auth().expect("auth must be preserved");
    assert_eq!(stored.bearer.as_deref(), Some("bearer-token"));
    assert_eq!(
        stored.basic.as_ref().map(|b| b.username.as_str()),
        Some("alice")
    );
    assert_eq!(stored.api_keys.len(), 3);

    let cleared = client.with_auth_override(None);
    assert!(cleared.auth().is_none());

    let replacement = ClientAuth {
        basic: None,
        bearer: Some("override-token".to_string()),
        api_keys: Vec::new(),
    };
    let overridden = cleared.with_auth_override(Some(replacement));
    assert_eq!(overridden.base_url(), "https://example.com/base");
    let overridden_auth = overridden.auth().expect("override auth must be stored");
    assert_eq!(overridden_auth.bearer.as_deref(), Some("override-token"));
    assert!(overridden_auth.basic.is_none());
    assert!(overridden_auth.api_keys.is_empty());

    let req = overridden
        .http()
        .get(overridden.url("/ping"))
        .build()
        .unwrap();
    assert_eq!(req.url().as_str(), "https://example.com/base/ping");
}

#[test]
fn api_key_lookup_returns_matching_entry() {
    let auth = sample_auth();
    assert_eq!(
        auth.api_key(ApiKeyLocation::Header, "x-api-key")
            .expect("missing header key")
            .value,
        "header-secret"
    );
    assert_eq!(
        auth.api_key(ApiKeyLocation::Header, "X-API-KEY")
            .expect("header api key lookup must ignore ASCII case")
            .value,
        "header-secret"
    );
    assert_eq!(
        auth.api_key(ApiKeyLocation::Query, "api_key")
            .expect("missing query key")
            .value,
        "query-secret"
    );
    assert_eq!(
        auth.api_key(ApiKeyLocation::Cookie, "session")
            .expect("missing cookie key")
            .value,
        "cookie-secret"
    );
    assert!(auth.api_key(ApiKeyLocation::Query, "API_KEY").is_none());
    assert!(auth.api_key(ApiKeyLocation::Cookie, "SESSION").is_none());
    assert!(auth.api_key(ApiKeyLocation::Header, "missing").is_none());
}

#[test]
fn apply_auth_headers_covers_basic_header_cookie_and_query_variants() {
    let client = Client::with_auth("https://example.com", sample_auth());
    let mut headers = HeaderMap::new();

    client
        .apply_auth_headers(&mut headers, ClientAuthRequirement::Basic)
        .unwrap();
    assert_eq!(
        headers.get(reqwest::header::AUTHORIZATION).unwrap(),
        "Basic YWxpY2U="
    );

    client
        .apply_auth_headers(
            &mut headers,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Header,
                name: "x-api-key",
            },
        )
        .unwrap();
    assert_eq!(headers.get("x-api-key").unwrap(), "header-secret");

    client
        .apply_auth_headers(
            &mut headers,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Cookie,
                name: "session",
            },
        )
        .unwrap();
    assert_eq!(headers.get(COOKIE).unwrap(), "session=cookie-secret");

    headers.insert(COOKIE, HeaderValue::from_static("existing=1"));
    client
        .apply_auth_headers(
            &mut headers,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Cookie,
                name: "session",
            },
        )
        .unwrap();
    assert_eq!(
        headers.get(COOKIE).unwrap(),
        "existing=1; session=cookie-secret"
    );

    headers.insert(COOKIE, HeaderValue::from_static(""));
    client
        .apply_auth_headers(
            &mut headers,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Cookie,
                name: "session",
            },
        )
        .unwrap();
    assert_eq!(headers.get(COOKIE).unwrap(), "session=cookie-secret");

    let headers_before = headers.clone();
    client
        .apply_auth_headers(
            &mut headers,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Query,
                name: "api_key",
            },
        )
        .unwrap();
    assert_eq!(headers, headers_before);
}

#[test]
fn apply_auth_reports_missing_and_invalid_credentials() {
    let client = Client::new("https://example.com");
    let mut req = client
        .http()
        .get("https://example.com/data")
        .build()
        .unwrap();
    let err = client
        .apply_auth(&mut req, ClientAuthRequirement::Bearer)
        .unwrap_err();
    assert_eq!(err.code, 401);
    assert_eq!(err.message, "Unauthorized");

    let invalid_header_name = Client::with_auth(
        "https://example.com",
        ClientAuth {
            basic: None,
            bearer: None,
            api_keys: vec![ApiKeyAuth {
                location: ApiKeyLocation::Header,
                name: "bad header".to_string(),
                value: "value".to_string(),
            }],
        },
    );
    let err = invalid_header_name
        .apply_auth_headers(
            &mut HeaderMap::new(),
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Header,
                name: "bad header",
            },
        )
        .unwrap_err();
    assert_eq!(err.code, 400);
    assert!(
        err.message.contains("InvalidHeaderName"),
        "unexpected error message: {}",
        err.message
    );

    let invalid_cookie = Client::with_auth(
        "https://example.com",
        ClientAuth {
            basic: None,
            bearer: None,
            api_keys: vec![ApiKeyAuth {
                location: ApiKeyLocation::Cookie,
                name: "session".to_string(),
                value: "bad\ncookie".to_string(),
            }],
        },
    );
    let err = invalid_cookie
        .apply_auth_headers(
            &mut HeaderMap::new(),
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Cookie,
                name: "session",
            },
        )
        .unwrap_err();
    assert_eq!(err.code, 400);
    assert!(
        err.message.contains("InvalidHeaderValue"),
        "unexpected error message: {}",
        err.message
    );

    let mut req = invalid_header_name
        .http()
        .get("https://example.com/data")
        .build()
        .unwrap();
    let err = invalid_header_name
        .apply_auth(
            &mut req,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Header,
                name: "bad header",
            },
        )
        .unwrap_err();
    assert_eq!(err.code, 400);
    assert!(
        err.message.contains("InvalidHeaderName"),
        "unexpected error message: {}",
        err.message
    );
}

#[test]
fn apply_auth_to_ws_url_updates_query_and_surfaces_errors() {
    let client = Client::with_auth("https://example.com", sample_auth());
    let mut ws_url = "ws://example.com/chat".to_string();
    client
        .apply_auth_to_ws_url(
            &mut ws_url,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Query,
                name: "api_key",
            },
        )
        .unwrap();
    assert_eq!(ws_url, "ws://example.com/chat?api_key=query-secret");

    let mut ws_url = "not a url".to_string();
    let err = client
        .apply_auth_to_ws_url(
            &mut ws_url,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Query,
                name: "api_key",
            },
        )
        .unwrap_err();
    assert_eq!(err.code, 500);
    assert!(!err.message.is_empty());
    assert_eq!(ws_url, "not a url");

    let client = Client::new("https://example.com");
    let mut ws_url = "ws://example.com/chat".to_string();
    let err = client
        .apply_auth_to_ws_url(
            &mut ws_url,
            ClientAuthRequirement::ApiKey {
                location: ApiKeyLocation::Query,
                name: "missing",
            },
        )
        .unwrap_err();
    assert_eq!(err.code, 401);
    assert_eq!(err.message, "Unauthorized");
    assert_eq!(ws_url, "ws://example.com/chat");

    let mut ws_url = "ws://example.com/chat".to_string();
    client
        .apply_auth_to_ws_url(&mut ws_url, ClientAuthRequirement::Bearer)
        .unwrap();
    assert_eq!(ws_url, "ws://example.com/chat");
}

#[test]
fn url_and_ws_url_cover_join_concat_and_scheme_validation() {
    let client = Client::new("https://example.com/base/");
    assert_eq!(client.url("/users"), "https://example.com/base/users");

    let client = Client::new("http://example.com/base");
    assert_eq!(
        client.ws_url("/chat").unwrap(),
        "ws://example.com/base/chat"
    );

    let invalid = Client::new("not a url");
    assert_eq!(invalid.url("/users"), "not a url/users");
    assert_eq!(invalid.url("users"), "not a url/users");

    let invalid = Client::new("not a url/");
    assert_eq!(invalid.url("/users"), "not a url/users");

    let ftp = Client::new("ftp://example.com/base");
    let err = ftp.ws_url("/chat").unwrap_err();
    assert_eq!(err.code, 500);
    assert_eq!(err.message, "unsupported base_url scheme for websocket");

    let invalid = Client::new("not a url");
    let err = invalid.ws_url("/chat").unwrap_err();
    assert_eq!(err.code, 500);
    assert_eq!(err.message, "invalid base_url");
}

#[test]
fn client_runtime_error_and_request_round_trip() {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/json"),
    );
    let req = xidl_rust_axum::Request::new(headers, "test-payload".to_string());
    assert_eq!(
        req.headers().get(http::header::CONTENT_TYPE),
        Some(&http::HeaderValue::from_static("application/json"))
    );
    assert_eq!(req.into_inner(), "test-payload");

    let err = xidl_rust_axum::Error::from_http_response(http::StatusCode::BAD_REQUEST, None);
    assert_eq!(err.code, 400);
    assert_eq!(err.message, "http error: 400");
    assert_eq!(err.http_status(), http::StatusCode::BAD_REQUEST);

    let from_body = xidl_rust_axum::Error::from_http_response(
        http::StatusCode::BAD_REQUEST,
        Some(xidl_rust_axum::ErrorBody {
            code: 422,
            msg: "validation failed".into(),
        }),
    );
    assert_eq!(from_body.code, 422);
    assert_eq!(from_body.message, "validation failed");
    assert_eq!(
        from_body.http_status(),
        http::StatusCode::UNPROCESSABLE_ENTITY
    );
}
