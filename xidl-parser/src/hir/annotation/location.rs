use serde::{Deserialize, Serialize};

pub use xidl_http::ParameterLocation;

/// The location and wire name declared by `@version(in = ..., name = ...)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionParameter {
    /// Where generated clients carry their module's version value.
    pub location: ParameterLocation,
    /// The parameter's name at that location.
    pub name: String,
}
