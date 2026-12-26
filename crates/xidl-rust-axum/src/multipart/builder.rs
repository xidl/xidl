use crate::{Result, SerializeFactory};
use serde::Serialize;
use xidl_http::{MIME_JSON, MIME_OCTET_STREAM, MIME_TEXT_PLAIN};

struct MultipartPart {
    name: String,
    filename: Option<String>,
    content_type: Option<&'static str>,
    body: Vec<u8>,
}

/// Builds a binary-safe RFC 7578 `multipart/form-data` request payload.
#[derive(Default)]
pub struct MultipartBuilder {
    parts: Vec<MultipartPart>,
}

impl MultipartBuilder {
    /// Creates an empty multipart form builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one binary file part with `Content-Type: application/octet-stream`.
    pub fn binary(mut self, name: &str, bytes: impl AsRef<[u8]>) -> Self {
        self.parts.push(MultipartPart {
            name: name.to_string(),
            filename: Some(name.to_string()),
            content_type: Some(MIME_OCTET_STREAM),
            body: bytes.as_ref().to_vec(),
        });
        self
    }

    /// Appends an optional binary file part when `bytes` is `Some`.
    pub fn optional_binary<B: AsRef<[u8]>>(self, name: &str, bytes: Option<B>) -> Self {
        match bytes {
            Some(bytes) => self.binary(name, bytes),
            None => self,
        }
    }

    /// Appends repeated binary file parts under `name`.
    pub fn binary_list<I, B>(mut self, name: &str, items: I) -> Self
    where
        I: IntoIterator<Item = B>,
        B: AsRef<[u8]>,
    {
        for item in items {
            self = self.binary(name, item);
        }
        self
    }

    /// Appends optional repeated binary file parts when `items` is `Some`.
    pub fn optional_binary_list<I, B>(self, name: &str, items: Option<I>) -> Self
    where
        I: IntoIterator<Item = B>,
        B: AsRef<[u8]>,
    {
        match items {
            Some(items) => self.binary_list(name, items),
            None => self,
        }
    }

    /// Appends one UTF-8 plain text part serialized with `text/plain`.
    pub fn text<T: Serialize>(mut self, name: &str, value: &T) -> Result<Self> {
        let body = SerializeFactory::new(MIME_TEXT_PLAIN).to_vec(value)?;
        self.parts.push(MultipartPart {
            name: name.to_string(),
            filename: None,
            content_type: None,
            body,
        });
        Ok(self)
    }

    /// Appends an optional UTF-8 plain text part when `value` is `Some`.
    pub fn optional_text<T: Serialize>(self, name: &str, value: Option<&T>) -> Result<Self> {
        match value {
            Some(value) => self.text(name, value),
            None => Ok(self),
        }
    }

    /// Appends repeated UTF-8 plain text parts under `name`.
    pub fn text_list<I, T>(mut self, name: &str, items: I) -> Result<Self>
    where
        I: IntoIterator<Item = T>,
        T: Serialize,
    {
        for item in items {
            self = self.text(name, &item)?;
        }
        Ok(self)
    }

    /// Appends optional repeated UTF-8 plain text parts when `items` is `Some`.
    pub fn optional_text_list<I, T>(self, name: &str, items: Option<I>) -> Result<Self>
    where
        I: IntoIterator<Item = T>,
        T: Serialize,
    {
        match items {
            Some(items) => self.text_list(name, items),
            None => Ok(self),
        }
    }

    /// Appends one JSON-encoded part with `Content-Type: application/json`.
    pub fn json<T: Serialize>(mut self, name: &str, value: &T) -> Result<Self> {
        let body = SerializeFactory::new(MIME_JSON).to_vec(value)?;
        self.parts.push(MultipartPart {
            name: name.to_string(),
            filename: None,
            content_type: Some(MIME_JSON),
            body,
        });
        Ok(self)
    }

    /// Appends an optional JSON-encoded part when `value` is `Some`.
    pub fn optional_json<T: Serialize>(self, name: &str, value: Option<&T>) -> Result<Self> {
        match value {
            Some(value) => self.json(name, value),
            None => Ok(self),
        }
    }

    /// Finalizes the form and returns `(content_type_header, body_bytes)`.
    pub fn finish(self) -> (String, Vec<u8>) {
        let boundary = self.select_boundary();
        let mut out = Vec::new();
        for part in &self.parts {
            out.extend_from_slice(b"--");
            out.extend_from_slice(boundary.as_bytes());
            out.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"");
            out.extend_from_slice(Self::escape_param(&part.name).as_bytes());
            out.push(b'"');
            if let Some(filename) = &part.filename {
                out.extend_from_slice(b"; filename=\"");
                out.extend_from_slice(Self::escape_param(filename).as_bytes());
                out.push(b'"');
            }
            out.extend_from_slice(b"\r\n");
            if let Some(content_type) = part.content_type {
                out.extend_from_slice(b"Content-Type: ");
                out.extend_from_slice(content_type.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(b"\r\n");
            out.extend_from_slice(&part.body);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b"--");
        out.extend_from_slice(boundary.as_bytes());
        out.extend_from_slice(b"--\r\n");
        (format!("multipart/form-data; boundary={boundary}"), out)
    }

    fn select_boundary(&self) -> String {
        let mut counter: u64 = 0;
        loop {
            let candidate = format!("xidl-multipart-boundary-{counter}");
            let needle = candidate.as_bytes();
            let collides = self
                .parts
                .iter()
                .any(|part| Self::contains_bytes(&part.body, needle));
            if !collides {
                return candidate;
            }
            counter += 1;
        }
    }

    fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
        !needle.is_empty()
            && haystack
                .windows(needle.len())
                .any(|window| window == needle)
    }

    fn escape_param(value: &str) -> String {
        let mut escaped = String::with_capacity(value.len());
        for ch in value.chars() {
            match ch {
                '"' => escaped.push_str("%22"),
                '\r' => escaped.push_str("%0D"),
                '\n' => escaped.push_str("%0A"),
                other => escaped.push(other),
            }
        }
        escaped
    }
}
