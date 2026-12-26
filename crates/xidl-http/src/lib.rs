//! HTTP protocol definitions shared by the compiler and transport runtimes.
//!
//! This crate has no parser, network, or async runtime dependencies.

mod content_type;
mod method;
mod parameter_location;
mod protocol;
mod utils;

pub use content_type::ContentType;
pub use method::HttpMethod;
pub use parameter_location::ParameterLocation;
pub use protocol::{
    DEPRECATION_AFTER_HEADER, DEPRECATION_HEADER, DEPRECATION_SINCE_HEADER, EXCEPTION_STATUS_RANGE,
    MIME_EVENT_STREAM, MIME_FORM_URLENCODED, MIME_JSON, MIME_MSGPACK, MIME_MULTIPART_FORM_DATA,
    MIME_NDJSON, MIME_OCTET_STREAM, MIME_TEXT_PLAIN,
};
pub use utils::canonical_media_type;
