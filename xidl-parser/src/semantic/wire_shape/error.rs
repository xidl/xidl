//! Failures resolving a projected wire object.

use std::{error::Error, fmt};

/// A type lookup, case payload or promoted member has no unambiguous object shape.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShapeError {
    /// The requested declaration is absent.
    UnresolvedType(String),
    /// A scoped reference has no binding.
    UnresolvedStruct(String),
    /// The requested struct has multiple definitions.
    AmbiguousStruct(String),
    /// A scoped reference has multiple bindings.
    AmbiguousType(String),
    /// A typedef resolves back to itself.
    CyclicAlias(String),
    /// A named type lacks a complete struct definition.
    IncompleteStruct(String),
    /// The name binds to a different declaration kind.
    NotStruct(String),
    /// A non-object type cannot supply the required fields.
    ExpectedStruct,
    /// A map may collect remaining keys but cannot define a case payload.
    MapPayload,
    /// The case declarator is an array.
    ArrayPayload,
    /// An array typedef cannot resolve to a struct.
    ArrayAlias(String),
    /// A promoted field cannot be an array.
    PromotedArray(String),
    /// A promoted field could not be resolved in its declaring scope.
    InvalidPromotion { field: String, source: Box<Self> },
    /// A promotion chain reaches one of its ancestors.
    CyclicPromotion(String),
    /// Two fields claim the same wire key.
    DuplicateKey { path: String, key: String },
    /// A closed object cannot also collect remaining keys.
    FinalCatchAll(String),
    /// More than one field claims the remaining keys.
    MultipleCatchAll(String),
}

impl fmt::Display for ShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnresolvedType(path) => write!(f, "unresolved type '{path}'"),
            Self::UnresolvedStruct(path) => write!(f, "unresolved struct '{path}'"),
            Self::AmbiguousStruct(path) => write!(f, "ambiguous struct '{path}'"),
            Self::AmbiguousType(path) => write!(f, "ambiguous type '{path}'"),
            Self::CyclicAlias(path) => write!(f, "cyclic typedef through '{path}'"),
            Self::IncompleteStruct(path) => write!(f, "'{path}' is not a complete struct"),
            Self::NotStruct(path) => write!(f, "'{path}' is not a struct"),
            Self::ExpectedStruct => f.write_str("expected a struct"),
            Self::MapPayload => f.write_str("expected a struct payload, found a map"),
            Self::ArrayPayload => {
                f.write_str("@discriminator requires a struct payload, found an array")
            }
            Self::ArrayAlias(path) => write!(f, "'{path}' is an array, expected a struct"),
            Self::PromotedArray(field) => write!(f, "@flatten cannot promote array '{field}'"),
            Self::InvalidPromotion { field, source } => write!(f, "@flatten '{field}': {source}"),
            Self::CyclicPromotion(path) => write!(f, "cyclic @flatten through '{path}'"),
            Self::DuplicateKey { path, key } => write!(f, "duplicate wire key '{key}' in '{path}'"),
            Self::FinalCatchAll(field) => write!(f, "@final conflicts with catch-all '{field}'"),
            Self::MultipleCatchAll(field) => {
                write!(f, "multiple catch-all fields including '{field}'")
            }
        }
    }
}

impl Error for ShapeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidPromotion { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}
