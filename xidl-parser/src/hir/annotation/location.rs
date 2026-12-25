use serde::{Deserialize, Serialize};

/// Wire locations supported by named request parameters such as API keys and version selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParameterLocation {
    /// A request header; names ignore ASCII case.
    Header,
    /// A query parameter; names are case-sensitive.
    Query,
    /// A cookie parameter; names are case-sensitive.
    Cookie,
}

impl ParameterLocation {
    /// Recognizes the annotation spelling, ignoring ASCII case.
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "header" => Some(Self::Header),
            "query" => Some(Self::Query),
            "cookie" => Some(Self::Cookie),
            _ => None,
        }
    }

    /// Returns the canonical annotation spelling for this parameter location.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Query => "query",
            Self::Cookie => "cookie",
        }
    }

    /// Compares wire names using this location's case-sensitivity rule.
    pub fn names_equal(self, first: &str, second: &str) -> bool {
        match self {
            Self::Header => first.eq_ignore_ascii_case(second),
            Self::Query | Self::Cookie => first == second,
        }
    }
}

/// The location and wire name declared by `@version(in = ..., name = ...)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionParameter {
    /// Where generated clients carry their module's version value.
    pub location: ParameterLocation,
    /// The parameter's name at that location.
    pub name: String,
}
