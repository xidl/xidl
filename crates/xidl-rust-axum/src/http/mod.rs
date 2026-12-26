use http::{HeaderMap, header};

/// Shared HTTP protocol types and media type constants from `xidl-http`.
pub use xidl_http::{
    ContentType, MIME_EVENT_STREAM, MIME_FORM_URLENCODED, MIME_JSON, MIME_MSGPACK,
    MIME_MULTIPART_FORM_DATA, MIME_NDJSON, MIME_OCTET_STREAM, MIME_TEXT_PLAIN,
};

/// Returns `true` when the request accepts `expected` according to `Accept`.
///
/// Missing `Accept` headers are treated as accepting any media type.
pub fn accepts_media_type(headers: &HeaderMap, expected: &str) -> bool {
    let expected = xidl_http::canonical_media_type(expected);
    let Some((expected_type, _)) = expected.split_once('/') else {
        return false;
    };
    let values = headers.get_all(header::ACCEPT);
    if values.iter().next().is_none() {
        return true;
    }
    for value in values {
        let Ok(value) = value.to_str() else {
            continue;
        };
        for item in value.split(',') {
            let media = xidl_http::canonical_media_type(item);
            if media.is_empty() || media == "*/*" {
                return true;
            }
            if media == expected {
                return true;
            }
            if let Some((ty, sub)) = media.split_once('/') {
                if sub == "*" && ty == expected_type {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns `true` when `Content-Type` matches `expected`, ignoring parameters.
pub fn content_type_matches(headers: &HeaderMap, expected: &str) -> bool {
    let Some(content_type) = headers.get(header::CONTENT_TYPE) else {
        return false;
    };
    let Ok(content_type) = content_type.to_str() else {
        return false;
    };
    media_type_eq(content_type, expected)
}

/// Compares two media types case-insensitively after canonicalization.
pub fn media_type_eq(actual: &str, expected: &str) -> bool {
    let actual = xidl_http::canonical_media_type(actual);
    let expected = xidl_http::canonical_media_type(expected);
    actual.contains('/') && expected.contains('/') && actual == expected
}

/// Extracts the bare media type without parameters.
pub fn canonical_media_type(value: &str) -> Option<&str> {
    let media = value.split(';').next()?.trim();
    if media.contains('/') {
        Some(media)
    } else {
        None
    }
}

/// Parses `Set-Cookie` header values into a cookie-name → values map.
///
/// Only the first `name=value` pair of each header counts; attributes
/// (`Path=`, `HttpOnly`, …) are ignored.
pub fn parse_set_cookies<'a, I>(values: I) -> std::collections::HashMap<String, Vec<String>>
where
    I: Iterator<Item = &'a http::HeaderValue>,
{
    let mut map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for header_value in values {
        let Ok(cookie_str) = header_value.to_str() else {
            continue;
        };
        if let Ok(cookie) = cookie::Cookie::parse_encoded(cookie_str) {
            map.entry(cookie.name().to_string())
                .or_default()
                .push(cookie.value().to_string());
        }
    }
    map
}

/// Serde helper functions used by generated request models.
pub mod serde_ext {
    use serde::Deserialize;
    use serde::de::{self, Deserializer};

    /// Uses the field default when absent, but rejects explicit `null`.
    pub fn default_on_missing_reject_null<'de, D, T>(deserializer: D) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
        T: serde::Deserialize<'de>,
    {
        Option::<T>::deserialize(deserializer)?
            .ok_or_else(|| de::Error::custom("null is not allowed"))
    }

    /// Deserializes a present optional field without interpreting empty text as absence.
    ///
    /// Generated query fields combine this with `serde(default)` so omission alone
    /// produces `None`; present strings and collection elements retain empty values.
    pub fn deserialize_present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        T::deserialize(deserializer).map(Some)
    }
}

#[cfg(test)]
mod tests;
