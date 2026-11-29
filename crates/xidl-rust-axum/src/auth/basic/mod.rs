#[cfg(feature = "router")]
use axum::response::IntoResponse;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http::HeaderMap;
#[cfg(feature = "router")]
use http::HeaderValue;
use http::header::AUTHORIZATION;

/// Parsed HTTP Basic auth credentials.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BasicAuth {
    /// Username portion of the credential.
    pub username: String,
    /// Optional password portion of the credential.
    pub password: Option<String>,
}

/// Errors returned while parsing Basic auth credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasicAuthError {
    /// No `Authorization` header was present.
    Missing,
    /// The header existed but was malformed.
    Invalid,
}

/// Extracts Basic auth credentials from request headers.
pub fn extract_basic_auth(headers: &HeaderMap) -> Result<BasicAuth, BasicAuthError> {
    let value = headers.get(AUTHORIZATION).ok_or(BasicAuthError::Missing)?;
    let value = value.to_str().map_err(|_| BasicAuthError::Invalid)?;
    parse_basic_auth(value)
}

/// Parses an `Authorization: Basic ...` header value.
pub fn parse_basic_auth(value: &str) -> Result<BasicAuth, BasicAuthError> {
    let value = value.trim();
    let (scheme, token) = value.split_once(' ').ok_or(BasicAuthError::Invalid)?;
    if !scheme.eq_ignore_ascii_case("Basic") {
        return Err(BasicAuthError::Invalid);
    }
    if token.is_empty() {
        return Err(BasicAuthError::Invalid);
    }
    let decoded = STANDARD
        .decode(token.as_bytes())
        .map_err(|_| BasicAuthError::Invalid)?;
    let decoded = String::from_utf8(decoded).map_err(|_| BasicAuthError::Invalid)?;
    let (username, password) = match decoded.split_once(':') {
        Some((user, pass)) => (user.to_string(), Some(pass.to_string())),
        None => (decoded, None),
    };
    Ok(BasicAuth { username, password })
}

#[cfg(feature = "router")]
/// Builds a `401 Unauthorized` response with a Basic auth challenge.
pub fn unauthorized_response(realm: &str) -> axum::response::Response {
    let mut resp = crate::Error::unauthorized().into_response();
    let realm = sanitize_realm(realm);
    let header_value = format!("Basic realm=\"{}\"", realm);
    if let Ok(value) = HeaderValue::from_str(&header_value) {
        resp.headers_mut()
            .insert(http::header::WWW_AUTHENTICATE, value);
    }
    resp
}

#[cfg(feature = "router")]
fn sanitize_realm(realm: &str) -> String {
    let mut out = String::new();
    for ch in realm.chars() {
        if ch == '"' || ch == '\\' || ch.is_control() {
            continue;
        }
        out.push(ch);
    }
    if out.is_empty() {
        "xidl".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests;
