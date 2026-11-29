#[cfg(feature = "router")]
use axum_extra::headers::{Error as HeaderError, Header};
#[cfg(feature = "router")]
use http::HeaderValue;
#[cfg(feature = "router")]
use http::header::AUTHORIZATION;
#[cfg(feature = "router")]
use http::header::HeaderName;

pub use crate::auth::basic::{BasicAuth, BasicAuthError, extract_basic_auth, parse_basic_auth};

/// Serializable bearer token payload.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BearerAuth {
    /// Bearer token without the scheme prefix.
    pub token: String,
}

impl BearerAuth {
    /// Converts a decoded typed header into a serializable token wrapper.
    pub fn from_header(header: BearerHeader) -> Self {
        let token = header.token().to_string();
        let token = if token.is_empty() {
            String::default()
        } else {
            token
        };
        Self { token }
    }
}

/// Typed `Authorization: Bearer ...` header.
#[derive(Debug, Clone)]
pub struct BearerHeader {
    token: String,
}

impl BearerHeader {
    /// Returns the bearer token value.
    pub fn token(&self) -> &str {
        &self.token
    }
}

#[cfg(feature = "router")]
impl Header for BearerHeader {
    fn name() -> &'static HeaderName {
        &AUTHORIZATION
    }

    fn decode<'i, I>(values: &mut I) -> Result<Self, HeaderError>
    where
        I: Iterator<Item = &'i HeaderValue>,
    {
        let value = values.next().ok_or_else(HeaderError::invalid)?;
        let value = value.to_str().map_err(|_| HeaderError::invalid())?;
        let value = value.trim();
        if value.is_empty() {
            return Err(HeaderError::invalid());
        }
        let (scheme, token) = value.split_once(' ').unwrap_or((value, ""));
        if !scheme.eq_ignore_ascii_case("Bearer") {
            return Err(HeaderError::invalid());
        }
        Ok(Self {
            token: token.trim_start().to_string(),
        })
    }

    fn encode<E: Extend<HeaderValue>>(&self, values: &mut E) {
        let value = if self.token.is_empty() {
            "Bearer".to_string()
        } else {
            format!("Bearer {}", self.token)
        };
        if let Ok(header_value) = HeaderValue::from_str(&value) {
            values.extend(std::iter::once(header_value));
        }
    }
}

#[cfg(test)]
mod tests;
