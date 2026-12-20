//! Check the wire keys of an entire object before a typed decoder can ignore them.

use serde::de::value::{BorrowedStrDeserializer, MapAccessDeserializer};
use serde::de::{DeserializeSeed, Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;
use std::marker::PhantomData;

/// Deserializes an object whose accepted keys include any promoted fields.
///
/// Pass the complete set of projected wire names. The deserializer can then
/// distinguish this object's fields from siblings when it is itself flattened.
/// Values and required-field checks remain the responsibility of `T`.
pub fn deserialize_closed<'de, T, D>(
    deserializer: D,
    fields: &'static [&'static str],
) -> Result<T, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    let visitor = ClosedObject {
        fields,
        marker: PhantomData,
    };
    deserializer.deserialize_struct(std::any::type_name::<T>(), fields, visitor)
}

struct ClosedObject<T> {
    fields: &'static [&'static str],
    marker: PhantomData<T>,
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for ClosedObject<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object with declared fields")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::deserialize(MapAccessDeserializer::new(CheckedKeys {
            map,
            fields: self.fields,
        }))
    }
}

struct CheckedKeys<A> {
    map: A,
    fields: &'static [&'static str],
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for CheckedKeys<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        let Some(key) = self.map.next_key::<String>()? else {
            return Ok(None);
        };
        let Some(&field) = self.fields.iter().find(|&&field| field == key) else {
            return Err(A::Error::unknown_field(&key, self.fields));
        };
        seed.deserialize(BorrowedStrDeserializer::new(field))
            .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, A::Error> {
        self.map.next_value_seed(seed)
    }
}

#[cfg(test)]
mod tests;
