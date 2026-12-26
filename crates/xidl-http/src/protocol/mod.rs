use std::ops::RangeInclusive;

/// JSON media type (`application/json`).
pub const MIME_JSON: &str = "application/json";

/// URL-encoded form media type (`application/x-www-form-urlencoded`).
pub const MIME_FORM_URLENCODED: &str = "application/x-www-form-urlencoded";

/// Multipart form-data media type (`multipart/form-data`).
pub const MIME_MULTIPART_FORM_DATA: &str = "multipart/form-data";

/// MessagePack media type (`application/msgpack`).
pub const MIME_MSGPACK: &str = "application/msgpack";

/// Binary octet-stream media type (`application/octet-stream`).
pub const MIME_OCTET_STREAM: &str = "application/octet-stream";

/// Plain text media type (`text/plain`).
pub const MIME_TEXT_PLAIN: &str = "text/plain";

/// Server-Sent Events media type (`text/event-stream`).
pub const MIME_EVENT_STREAM: &str = "text/event-stream";

/// Newline-delimited JSON media type (`application/x-ndjson`).
pub const MIME_NDJSON: &str = "application/x-ndjson";

/// Inclusive HTTP status code range allowed for exception responses.
pub const EXCEPTION_STATUS_RANGE: RangeInclusive<u16> = 300..=599;

/// Response header marking a deprecated HTTP operation.
pub const DEPRECATION_HEADER: &str = "x-api-deprecated";

/// Response header carrying the deprecation start timestamp.
pub const DEPRECATION_SINCE_HEADER: &str = "x-api-deprecated-since";

/// Response header carrying the deprecation sunset timestamp.
pub const DEPRECATION_AFTER_HEADER: &str = "x-api-deprecated-from";

#[cfg(test)]
mod tests;
