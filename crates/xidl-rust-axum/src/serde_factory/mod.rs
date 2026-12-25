use crate::{Error, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
#[cfg(feature = "msgpack")]
use xidl_http::MIME_MSGPACK;
use xidl_http::{MIME_FORM_URLENCODED, MIME_JSON, MIME_TEXT_PLAIN, canonical_media_type};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SerdeKind {
    Json,
    Form,
    #[cfg(feature = "msgpack")]
    Msgpack,
    Plain,
    Unsupported,
}

impl SerdeKind {
    fn from_mime(mime: &str) -> Option<Self> {
        match canonical_media_type(mime).as_str() {
            MIME_JSON => Some(Self::Json),
            MIME_FORM_URLENCODED => Some(Self::Form),
            MIME_TEXT_PLAIN => Some(Self::Plain),
            #[cfg(feature = "msgpack")]
            MIME_MSGPACK => Some(Self::Msgpack),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Serializes payloads according to a negotiated MIME type.
pub struct SerializeFactory {
    mime: &'static str,
    kind: SerdeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Deserializes payloads according to a negotiated MIME type.
pub struct DeserializeFactory {
    mime: &'static str,
    kind: SerdeKind,
}

impl SerializeFactory {
    /// Creates a serializer for a supported MIME type.
    ///
    /// Supported values are `application/json`,
    /// `application/x-www-form-urlencoded`, `text/plain`, and
    /// `application/msgpack` when the `msgpack` feature is enabled.
    /// Optional media type parameters (such as `; charset=utf-8`) are ignored.
    /// Unsupported values defer the failure to [`to_vec`](Self::to_vec);
    /// use [`try_new`](Self::try_new) for eager validation.
    pub fn new(mime: &'static str) -> Self {
        Self {
            mime,
            kind: SerdeKind::from_mime(mime).unwrap_or(SerdeKind::Unsupported),
        }
    }

    /// Creates a serializer, rejecting unsupported MIME types.
    pub fn try_new(mime: &'static str) -> Result<Self> {
        let kind = SerdeKind::from_mime(mime)
            .ok_or_else(|| Error::new(415, format!("unsupported mime type: {mime}")))?;
        Ok(Self { mime, kind })
    }

    /// Returns the configured MIME type.
    pub const fn mime(&self) -> &'static str {
        self.mime
    }

    /// Serializes a value into bytes using the configured format.
    pub fn to_vec<T>(&self, value: &T) -> Result<Vec<u8>>
    where
        T: Serialize,
    {
        match self.kind {
            SerdeKind::Json => serde_json::to_vec(value)
                .map_err(|err| Error::new(500, format!("serialize {} failed: {err}", self.mime))),
            SerdeKind::Form => serde_urlencoded::to_string(value)
                .map(|value| value.into_bytes())
                .map_err(|err| Error::new(500, format!("serialize {} failed: {err}", self.mime))),
            #[cfg(feature = "msgpack")]
            SerdeKind::Msgpack => rmp_serde::to_vec(value)
                .map_err(|err| Error::new(500, format!("serialize {} failed: {err}", self.mime))),
            SerdeKind::Plain => serde_plain::to_string(value)
                .map(|value| value.into_bytes())
                .map_err(|err| Error::new(500, format!("serialize {} failed: {err}", self.mime))),
            SerdeKind::Unsupported => Err(Error::new(
                415,
                format!("serialize unsupported mime type: {}", self.mime),
            )),
        }
    }
}

impl DeserializeFactory {
    /// Deserializes a present optional field without interpreting empty text as absence.
    ///
    /// Delegates to [`crate::http::serde_ext::deserialize_present`].
    pub fn deserialize_present<'de, D, T>(
        deserializer: D,
    ) -> std::result::Result<Option<T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        crate::http::serde_ext::deserialize_present(deserializer)
    }

    /// Creates a deserializer for a supported MIME type.
    ///
    /// Optional media type parameters (such as `; charset=utf-8`) are ignored.
    pub fn new(mime: &'static str) -> Self {
        Self {
            mime,
            kind: SerdeKind::from_mime(mime).unwrap_or(SerdeKind::Unsupported),
        }
    }

    /// Creates a deserializer, rejecting unsupported MIME types.
    pub fn try_new(mime: &'static str) -> Result<Self> {
        let kind = SerdeKind::from_mime(mime)
            .ok_or_else(|| Error::new(415, format!("unsupported mime type: {mime}")))?;
        Ok(Self { mime, kind })
    }

    /// Returns the configured MIME type.
    pub const fn mime(&self) -> &'static str {
        self.mime
    }

    /// Deserializes bytes using the configured format.
    pub fn from_slice<T>(&self, bytes: &[u8]) -> Result<T>
    where
        T: DeserializeOwned,
    {
        match self.kind {
            SerdeKind::Json => serde_json::from_slice(bytes)
                .map_err(|err| Error::new(400, format!("deserialize {} failed: {err}", self.mime))),
            SerdeKind::Form => serde_urlencoded::from_bytes(bytes)
                .map_err(|err| Error::new(400, format!("deserialize {} failed: {err}", self.mime))),
            #[cfg(feature = "msgpack")]
            SerdeKind::Msgpack => rmp_serde::from_slice(bytes)
                .map_err(|err| Error::new(400, format!("deserialize {} failed: {err}", self.mime))),
            SerdeKind::Plain => {
                let s = std::str::from_utf8(bytes).map_err(|err| {
                    Error::new(400, format!("deserialize {} failed: {err}", self.mime))
                })?;
                serde_plain::from_str(s).map_err(|err| {
                    Error::new(400, format!("deserialize {} failed: {err}", self.mime))
                })
            }
            SerdeKind::Unsupported => Err(Error::new(
                415,
                format!("deserialize unsupported mime type: {}", self.mime),
            )),
        }
    }
}

#[cfg(test)]
mod tests;
