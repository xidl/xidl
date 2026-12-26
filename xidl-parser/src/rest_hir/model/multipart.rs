//! Multipart form-data part classification and helpers.

use super::{HttpBodyCodec, HttpRequestBodyField, HttpRequestBodyMapping};
use crate::hir;
use serde::{Deserialize, Serialize};

impl HttpRequestBodyMapping {
    /// Returns true when the request body uses `multipart/form-data`.
    pub fn is_multipart(&self) -> bool {
        self.codec == Some(HttpBodyCodec::Multipart)
            || self.content_type.as_deref().is_some_and(|ct| {
                xidl_http::canonical_media_type(ct) == xidl_http::MIME_MULTIPART_FORM_DATA
            })
    }
}

impl HttpRequestBodyField {
    /// Returns the resolved multipart wire encoding for this field.
    pub fn resolved_multipart_kind(&self) -> HttpMultipartPartKind {
        self.multipart_kind
            .unwrap_or_else(|| HttpMultipartPartKind::classify(&self.ty))
    }
}

/// Wire encoding category for one `multipart/form-data` request part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpMultipartPartKind {
    /// Raw binary part (`sequence<octet>`), including bounded byte sequences.
    Binary,
    /// Repeated raw binary parts (`sequence<sequence<octet>>`).
    BinaryList,
    /// UTF-8 plain text part for a scalar primitive or enum.
    Text,
    /// Repeated UTF-8 plain text parts for a sequence of scalars or enums.
    TextList,
    /// JSON-encoded part for composite values (`struct`, `union`, `map`, etc.).
    Json,
}

impl HttpMultipartPartKind {
    /// Classifies an IDL type into its multipart wire encoding without symbol lookup.
    pub fn classify(ty: &hir::TypeSpec) -> Self {
        Self::classify_with(ty, &|_| false)
    }

    /// Classifies a type using `is_enum` to recognize enum references as plain text.
    pub fn classify_with(ty: &hir::TypeSpec, is_enum: &impl Fn(&hir::ScopedName) -> bool) -> Self {
        if crate::rest_hir::is_byte_sequence(ty) {
            Self::Binary
        } else if Self::is_byte_sequence_list(ty) {
            Self::BinaryList
        } else if Self::is_text_scalar(ty, is_enum) {
            Self::Text
        } else if let hir::TypeSpec::SequenceType(seq) = ty
            && Self::is_text_scalar(&seq.ty, is_enum)
        {
            Self::TextList
        } else {
            Self::Json
        }
    }

    /// Returns true iff `ty` is `sequence<sequence<octet>>`.
    pub fn is_byte_sequence_list(ty: &hir::TypeSpec) -> bool {
        matches!(
            ty,
            hir::TypeSpec::SequenceType(seq) if crate::rest_hir::is_byte_sequence(&seq.ty)
        )
    }

    /// Returns true when `ty` encodes as a plain UTF-8 text part.
    pub fn is_text_scalar(ty: &hir::TypeSpec, is_enum: &impl Fn(&hir::ScopedName) -> bool) -> bool {
        match ty {
            hir::TypeSpec::IntegerType(_)
            | hir::TypeSpec::FloatingPtType
            | hir::TypeSpec::CharType
            | hir::TypeSpec::WideCharType
            | hir::TypeSpec::Boolean
            | hir::TypeSpec::StringType(_)
            | hir::TypeSpec::WideStringType(_)
            | hir::TypeSpec::FixedPtType(_) => true,
            hir::TypeSpec::ScopedName(name) => is_enum(name),
            _ => false,
        }
    }

    /// Returns the wire tag used by code generators and runtime descriptors.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Binary => "binary",
            Self::BinaryList => "binary_list",
            Self::Text => "text",
            Self::TextList => "text_list",
            Self::Json => "json",
        }
    }

    /// Returns the OpenAPI encoding `contentType` for this multipart part.
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Binary | Self::BinaryList => xidl_http::MIME_OCTET_STREAM,
            Self::Text | Self::TextList => xidl_http::MIME_TEXT_PLAIN,
            Self::Json => xidl_http::MIME_JSON,
        }
    }
}
