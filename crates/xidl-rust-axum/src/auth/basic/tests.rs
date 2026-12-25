use super::*;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
#[cfg(feature = "router")]
use http::header::WWW_AUTHENTICATE;

#[cfg(feature = "router")]
#[test]
fn unauthorized_response_sanitizes_realm() {
    let response = unauthorized_response("prod\\realm\"\n");
    let header = response.headers().get(WWW_AUTHENTICATE).unwrap();
    assert_eq!(header.to_str().unwrap(), "Basic realm=\"prodrealm\"");
}

#[cfg(feature = "router")]
#[test]
fn unauthorized_response_uses_default_realm_when_sanitized_empty() {
    let response = unauthorized_response("\"\n\\");
    let header = response.headers().get(WWW_AUTHENTICATE).unwrap();
    assert_eq!(header.to_str().unwrap(), "Basic realm=\"xidl\"");
}

#[test]
fn parse_basic_auth_handles_password_and_missing_password() {
    let with_password = format!("Basic {}", STANDARD.encode("alice:secret"));
    let parsed: crate::BasicAuth = parse_basic_auth(&with_password).unwrap();
    assert_eq!(parsed.username, "alice");
    assert_eq!(parsed.password.as_deref(), Some("secret"));

    let without_password = format!("Basic {}", STANDARD.encode("alice"));
    let parsed: crate::BasicAuth = parse_basic_auth(&without_password).unwrap();
    assert_eq!(parsed.username, "alice");
    assert_eq!(parsed.password, None);
}

#[test]
fn parse_basic_auth_rejects_invalid_values() {
    assert_eq!(
        parse_basic_auth("Bearer token").unwrap_err(),
        crate::BasicAuthError::Invalid
    );
    assert_eq!(
        parse_basic_auth("Basic !!!").unwrap_err(),
        crate::BasicAuthError::Invalid
    );
}

#[test]
fn extract_basic_auth_reports_missing_header() {
    assert_eq!(
        extract_basic_auth(&HeaderMap::new()).unwrap_err(),
        crate::BasicAuthError::Missing
    );
}
