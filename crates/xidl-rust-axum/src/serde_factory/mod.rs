use crate::{Error, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SerdeKind {
    Json,
    Form,
    #[cfg(feature = "msgpack")]
    Msgpack,
    Plain,
    Unsupported,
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
    /// Unsupported values defer the failure to [`to_vec`](Self::to_vec);
    /// use [`try_new`](Self::try_new) for eager validation.
    pub const fn new(mime: &'static str) -> Self {
        Self {
            mime,
            kind: match supported_kind_from_mime(mime) {
                Some(kind) => kind,
                None => SerdeKind::Unsupported,
            },
        }
    }

    /// Creates a serializer, rejecting unsupported MIME types.
    pub fn try_new(mime: &'static str) -> Result<Self> {
        let kind = supported_kind_from_mime(mime)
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
    /// Generated query fields combine this with `serde(default)` so omission alone
    /// produces `None`; present strings and collection elements retain empty values.
    pub fn deserialize_present<'de, D, T>(
        deserializer: D,
    ) -> std::result::Result<Option<T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        T::deserialize(deserializer).map(Some)
    }

    /// Creates a deserializer for a supported MIME type.
    pub const fn new(mime: &'static str) -> Self {
        Self {
            mime,
            kind: match supported_kind_from_mime(mime) {
                Some(kind) => kind,
                None => SerdeKind::Unsupported,
            },
        }
    }

    /// Creates a deserializer, rejecting unsupported MIME types.
    pub fn try_new(mime: &'static str) -> Result<Self> {
        let kind = supported_kind_from_mime(mime)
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

const fn supported_kind_from_mime(mime: &str) -> Option<SerdeKind> {
    if eq_ignore_ascii_case(mime, crate::http::ContentType::Json.as_str()) {
        Some(SerdeKind::Json)
    } else if eq_ignore_ascii_case(mime, "application/x-www-form-urlencoded") {
        Some(SerdeKind::Form)
    } else if eq_ignore_ascii_case(mime, crate::http::ContentType::Text.as_str()) {
        Some(SerdeKind::Plain)
    } else if eq_ignore_ascii_case(mime, "application/msgpack") {
        #[cfg(feature = "msgpack")]
        {
            Some(SerdeKind::Msgpack)
        }
        #[cfg(not(feature = "msgpack"))]
        {
            None
        }
    } else {
        None
    }
}

const fn eq_ignore_ascii_case(lhs: &str, rhs: &str) -> bool {
    let lhs = lhs.as_bytes();
    let rhs = rhs.as_bytes();
    if lhs.len() != rhs.len() {
        return false;
    }
    let mut index = 0;
    while index < lhs.len() {
        if to_ascii_lower(lhs[index]) != to_ascii_lower(rhs[index]) {
            return false;
        }
        index += 1;
    }
    true
}

const fn to_ascii_lower(byte: u8) -> u8 {
    if byte >= b'A' && byte <= b'Z' {
        byte + 32
    } else {
        byte
    }
}

#[cfg(test)]
mod tests;
