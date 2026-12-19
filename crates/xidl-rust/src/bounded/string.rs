use super::BoundExceeded;
use serde::{Deserialize, Deserializer, Serialize, de};
use std::{borrow::Borrow, fmt, ops::Deref, str::FromStr};

/// A UTF-8 string containing at most `MAX` Unicode scalar values.
///
/// Construction, growth, and deserialization reject values whose code point
/// count exceeds `MAX` without truncating.
///
/// ```
/// use xidl_rust::BoundedString;
/// let mut name = BoundedString::<3>::try_from("hi")?;
/// name.try_push('😀')?;
/// assert_eq!(name.char_len(), 3);
/// assert!(name.try_push('!').is_err());
/// # Ok::<(), xidl_rust::BoundExceeded>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct BoundedString<const MAX: usize>(String);

impl<const MAX: usize> BoundedString<MAX> {
    /// Constructs an empty bounded string.
    pub const fn new() -> Self {
        Self(String::new())
    }

    /// Returns the number of Unicode scalar values in this string.
    pub fn char_len(&self) -> usize {
        self.0.chars().count()
    }

    /// Borrows the string contents as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Appends one Unicode scalar value, leaving the string unchanged on overflow.
    pub fn try_push(&mut self, value: char) -> Result<(), BoundExceeded> {
        BoundExceeded::check("string", self.char_len().saturating_add(1), MAX)?;
        self.0.push(value);
        Ok(())
    }

    /// Appends a string slice, leaving the string unchanged on overflow.
    pub fn try_push_str(&mut self, value: &str) -> Result<(), BoundExceeded> {
        let next_len = self.char_len().saturating_add(value.chars().count());
        BoundExceeded::check("string", next_len, MAX)?;
        self.0.push_str(value);
        Ok(())
    }

    /// Removes the last Unicode scalar value, releasing one slot for subsequent growth.
    pub fn pop(&mut self) -> Option<char> {
        self.0.pop()
    }

    /// Consumes the bounded string, returning the inner `String` without copying.
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl<const MAX: usize> Default for BoundedString<MAX> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const MAX: usize> TryFrom<String> for BoundedString<MAX> {
    type Error = BoundExceeded;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        BoundExceeded::check("string", value.chars().count(), MAX)?;
        Ok(Self(value))
    }
}

impl<const MAX: usize> TryFrom<&str> for BoundedString<MAX> {
    type Error = BoundExceeded;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        BoundExceeded::check("string", value.chars().count(), MAX)?;
        Ok(Self(value.to_owned()))
    }
}

impl<const MAX: usize> FromStr for BoundedString<MAX> {
    type Err = BoundExceeded;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

impl<const MAX: usize> From<BoundedString<MAX>> for String {
    fn from(value: BoundedString<MAX>) -> Self {
        value.into_inner()
    }
}

impl<const MAX: usize> Deref for BoundedString<MAX> {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<const MAX: usize> AsRef<str> for BoundedString<MAX> {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> Borrow<str> for BoundedString<MAX> {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> fmt::Display for BoundedString<MAX> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl<const MAX: usize> PartialEq<str> for BoundedString<MAX> {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl<const MAX: usize> PartialEq<&str> for BoundedString<MAX> {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl<const MAX: usize> PartialEq<String> for BoundedString<MAX> {
    fn eq(&self, other: &String) -> bool {
        self.0 == *other
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for BoundedString<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<const MAX: usize>;

        impl<const MAX: usize> de::Visitor<'_> for Visitor<MAX> {
            type Value = BoundedString<MAX>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    formatter,
                    "a string with at most {MAX} Unicode scalar values"
                )
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                BoundedString::try_from(value).map_err(E::custom)
            }

            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                BoundedString::try_from(value).map_err(E::custom)
            }
        }

        deserializer.deserialize_string(Visitor::<MAX>)
    }
}
