//! Shared `@server_stream`, `@client_stream`, and `@bidi_stream` direction parsing.

use crate::annotations::AnnotationKind;
use crate::hir::{Annotation, annotation_name};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Typed error returned when streaming annotations on one operation conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamAnnotationError {
    /// Distinct streaming direction annotations were combined on one operation.
    MutuallyExclusive,
}

impl fmt::Display for StreamAnnotationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MutuallyExclusive => {
                f.write_str("@server_stream/@client_stream/@bidi_stream are mutually exclusive")
            }
        }
    }
}

impl std::error::Error for StreamAnnotationError {}

/// Streaming direction declared on an IDL operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamKind {
    /// Server-to-client stream (`@server_stream`).
    Server,
    /// Client-to-server stream (`@client_stream`).
    Client,
    /// Bidirectional stream (`@bidi_stream`).
    Bidi,
}

impl StreamKind {
    /// Parses the streaming direction from `annotations`, rejecting mutually exclusive combinations.
    pub fn from_annotations(
        annotations: &[Annotation],
    ) -> Result<Option<Self>, StreamAnnotationError> {
        let mut kind = None;
        for annotation in annotations {
            let Some(current) = annotation_name(annotation)
                .and_then(AnnotationKind::from_name)
                .and_then(|annotation_kind| match annotation_kind {
                    AnnotationKind::ServerStream => Some(Self::Server),
                    AnnotationKind::ClientStream => Some(Self::Client),
                    AnnotationKind::BidiStream => Some(Self::Bidi),
                    _ => None,
                })
            else {
                continue;
            };
            match kind {
                None => kind = Some(current),
                Some(prev) if prev == current => {}
                Some(_) => return Err(StreamAnnotationError::MutuallyExclusive),
            }
        }
        Ok(kind)
    }
}
