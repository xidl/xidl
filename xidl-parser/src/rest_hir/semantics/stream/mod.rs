//! HTTP streaming configuration parsed from stream annotations.

use crate::hir;
use serde::{Deserialize, Serialize};

use super::annotations::{annotation_name, annotation_params, normalize_annotation_params};

#[cfg(test)]
mod tests;

pub use crate::hir::StreamKind as HttpStreamKind;

/// Wire framing codec for HTTP streaming responses and requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpStreamCodec {
    /// Server-Sent Events (`text/event-stream`).
    Sse,
    /// Newline-delimited JSON (`application/x-ndjson`).
    Ndjson,
}

/// Resolved HTTP streaming direction and framing codec for an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpStreamConfig {
    /// Streaming direction, when the operation is streaming.
    pub kind: Option<HttpStreamKind>,
    /// Wire framing codec selected by `@stream_codec` or default rules.
    pub codec: HttpStreamCodec,
}

/// Parses HTTP streaming configuration from `annotations`.
pub fn http_stream_config(annotations: &[hir::Annotation]) -> Result<HttpStreamConfig, String> {
    let kind = HttpStreamKind::from_annotations(annotations).map_err(|err| err.to_string())?;
    let mut codec = match kind {
        Some(HttpStreamKind::Server) => HttpStreamCodec::Sse,
        Some(HttpStreamKind::Client | HttpStreamKind::Bidi) | None => HttpStreamCodec::Ndjson,
    };
    for annotation in annotations {
        let Some(name) = annotation_name(annotation) else {
            continue;
        };
        if !name.eq_ignore_ascii_case("stream_codec") {
            continue;
        }
        let value = annotation_params(annotation)
            .map(normalize_annotation_params)
            .and_then(|params| params.get("value").cloned())
            .unwrap_or_else(|| "sse".to_string());
        codec = match value.to_ascii_lowercase().as_str() {
            "sse" => HttpStreamCodec::Sse,
            "ndjson" => HttpStreamCodec::Ndjson,
            other => {
                return Err(format!(
                    "unsupported @stream_codec value '{other}', expected 'sse' or 'ndjson'"
                ));
            }
        };
    }
    Ok(HttpStreamConfig { kind, codec })
}
