use std::collections::BTreeMap;
use std::fmt::Display;

use axum::extract::{FromRequest, Multipart, Request};
use serde::de::DeserializeOwned;
use xidl_http::{MIME_JSON, MIME_MULTIPART_FORM_DATA, MIME_TEXT_PLAIN};

use crate::{DeserializeFactory, Error, Result};

/// Buffered `multipart/form-data` request parts indexed by field name.
#[derive(Debug, Default)]
pub struct MultipartData {
    parts: BTreeMap<String, Vec<Vec<u8>>>,
}

impl MultipartData {
    /// Extracts and validates all parts from an Axum `multipart/form-data` request.
    pub async fn from_request<S>(req: Request, state: &S) -> Result<Self>
    where
        S: Send + Sync,
    {
        if !crate::http::content_type_matches(req.headers(), MIME_MULTIPART_FORM_DATA) {
            return Err(Error::unsupported_media_type());
        }
        let mut multipart = Multipart::from_request(req, state)
            .await
            .map_err(|err| Error::new(err.status().as_u16(), err.body_text()))?;
        let mut parts: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
        while let Some(field) = multipart
            .next_field()
            .await
            .map_err(|err| Error::new(err.status().as_u16(), err.body_text()))?
        {
            let name = field
                .name()
                .ok_or_else(|| {
                    Error::new(400, "multipart field is missing Content-Disposition name")
                })?
                .to_owned();
            let bytes = field
                .bytes()
                .await
                .map_err(|err| Error::new(err.status().as_u16(), err.body_text()))?;
            parts.entry(name).or_default().push(bytes.to_vec());
        }
        Ok(Self { parts })
    }

    /// Takes a required binary part and converts it into `T`.
    pub fn take_binary<T>(&mut self, name: &str) -> Result<T>
    where
        T: TryFrom<Vec<u8>>,
        T::Error: Display,
    {
        let raw = self.take_required_single(name)?;
        T::try_from(raw).map_err(|err| {
            Error::new(
                400,
                format!("multipart field '{name}' invalid binary: {err}"),
            )
        })
    }

    /// Takes an optional binary part and converts it into `Option<T>`.
    pub fn take_optional_binary<T>(&mut self, name: &str) -> Result<Option<T>>
    where
        T: TryFrom<Vec<u8>>,
        T::Error: Display,
    {
        self.take_optional_single(name)?
            .map(|raw| {
                T::try_from(raw).map_err(|err| {
                    Error::new(
                        400,
                        format!("multipart field '{name}' invalid binary: {err}"),
                    )
                })
            })
            .transpose()
    }

    /// Takes repeated binary parts and converts each item and the outer collection.
    pub fn take_binary_list<T, Item>(&mut self, name: &str) -> Result<T>
    where
        Item: TryFrom<Vec<u8>>,
        Item::Error: Display,
        T: TryFrom<Vec<Item>>,
        T::Error: Display,
    {
        let raw_items = self.parts.remove(name).unwrap_or_default();
        Self::convert_binary_list(name, raw_items)
    }

    /// Takes optional repeated binary parts; absence yields `None`.
    pub fn take_optional_binary_list<T, Item>(&mut self, name: &str) -> Result<Option<T>>
    where
        Item: TryFrom<Vec<u8>>,
        Item::Error: Display,
        T: TryFrom<Vec<Item>>,
        T::Error: Display,
    {
        let Some(raw_items) = self.parts.remove(name) else {
            return Ok(None);
        };
        Self::convert_binary_list(name, raw_items).map(Some)
    }

    /// Takes a required UTF-8 plain text part and deserializes it into `T`.
    pub fn take_text<T: DeserializeOwned>(&mut self, name: &str) -> Result<T> {
        let raw = self.take_required_single(name)?;
        Self::decode_text(name, &raw)
    }

    /// Takes an optional UTF-8 plain text part and deserializes it into `Option<T>`.
    pub fn take_optional_text<T: DeserializeOwned>(&mut self, name: &str) -> Result<Option<T>> {
        self.take_optional_single(name)?
            .map(|raw| Self::decode_text(name, &raw))
            .transpose()
    }

    /// Takes repeated UTF-8 plain text parts and converts each item and the outer collection.
    pub fn take_text_list<T, Item>(&mut self, name: &str) -> Result<T>
    where
        Item: DeserializeOwned,
        T: TryFrom<Vec<Item>>,
        T::Error: Display,
    {
        let raw_items = self.parts.remove(name).unwrap_or_default();
        Self::convert_text_list(name, raw_items)
    }

    /// Takes optional repeated UTF-8 plain text parts; absence yields `None`.
    pub fn take_optional_text_list<T, Item>(&mut self, name: &str) -> Result<Option<T>>
    where
        Item: DeserializeOwned,
        T: TryFrom<Vec<Item>>,
        T::Error: Display,
    {
        let Some(raw_items) = self.parts.remove(name) else {
            return Ok(None);
        };
        Self::convert_text_list(name, raw_items).map(Some)
    }

    /// Takes a required JSON-encoded part and deserializes it into `T`.
    pub fn take_json<T: DeserializeOwned>(&mut self, name: &str) -> Result<T> {
        let raw = self.take_required_single(name)?;
        Self::decode_json(name, &raw)
    }

    /// Takes an optional JSON-encoded part and deserializes it into `Option<T>`.
    pub fn take_optional_json<T: DeserializeOwned>(&mut self, name: &str) -> Result<Option<T>> {
        self.take_optional_single(name)?
            .map(|raw| Self::decode_json(name, &raw))
            .transpose()
    }

    fn take_required_single(&mut self, name: &str) -> Result<Vec<u8>> {
        self.take_optional_single(name)?
            .ok_or_else(|| Error::new(400, format!("missing multipart field '{name}'")))
    }

    fn take_optional_single(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        let Some(mut values) = self.parts.remove(name) else {
            return Ok(None);
        };
        if values.len() > 1 {
            return Err(Error::new(
                400,
                format!("duplicate multipart field '{name}'"),
            ));
        }
        Ok(values.pop())
    }

    fn convert_binary_list<T, Item>(name: &str, raw_items: Vec<Vec<u8>>) -> Result<T>
    where
        Item: TryFrom<Vec<u8>>,
        Item::Error: Display,
        T: TryFrom<Vec<Item>>,
        T::Error: Display,
    {
        let items = raw_items
            .into_iter()
            .map(|raw| {
                Item::try_from(raw).map_err(|err| {
                    Error::new(
                        400,
                        format!("multipart field '{name}' invalid binary: {err}"),
                    )
                })
            })
            .collect::<Result<Vec<Item>>>()?;
        T::try_from(items)
            .map_err(|err| Error::new(400, format!("multipart field '{name}' invalid list: {err}")))
    }

    fn convert_text_list<T, Item>(name: &str, raw_items: Vec<Vec<u8>>) -> Result<T>
    where
        Item: DeserializeOwned,
        T: TryFrom<Vec<Item>>,
        T::Error: Display,
    {
        let items = raw_items
            .into_iter()
            .map(|raw| Self::decode_text(name, &raw))
            .collect::<Result<Vec<Item>>>()?;
        T::try_from(items)
            .map_err(|err| Error::new(400, format!("multipart field '{name}' invalid list: {err}")))
    }

    fn decode_text<T: DeserializeOwned>(name: &str, raw: &[u8]) -> Result<T> {
        DeserializeFactory::new(MIME_TEXT_PLAIN)
            .from_slice(raw)
            .map_err(|err| Error::new(400, format!("multipart field '{name}': {}", err.message)))
    }

    fn decode_json<T: DeserializeOwned>(name: &str, raw: &[u8]) -> Result<T> {
        DeserializeFactory::new(MIME_JSON)
            .from_slice(raw)
            .map_err(|err| Error::new(400, format!("multipart field '{name}': {}", err.message)))
    }
}
