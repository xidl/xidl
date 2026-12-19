//! Containers and strings that preserve IDL maximum lengths throughout their lifetime.

mod map;
mod string;
mod vec;

pub use map::BoundedMap;
pub use string::BoundedString;
pub use vec::BoundedVec;

/// A collection or string exceeds the maximum declared by its IDL contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{collection} length {actual} exceeds maximum {maximum}")]
pub struct BoundExceeded {
    /// Collection or string kind whose construction or modification failed.
    pub collection: &'static str,
    /// Length the operation would produce.
    pub actual: usize,
    /// Inclusive maximum length.
    pub maximum: usize,
}

impl BoundExceeded {
    fn check(collection: &'static str, actual: usize, maximum: usize) -> Result<(), Self> {
        if actual > maximum {
            Err(Self {
                collection,
                actual,
                maximum,
            })
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
