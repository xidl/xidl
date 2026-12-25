use serde::{Deserialize, Serialize};

/// Wire locations supported by named HTTP parameters such as API keys and version selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
        if value.eq_ignore_ascii_case("header") {
            Some(Self::Header)
        } else if value.eq_ignore_ascii_case("query") {
            Some(Self::Query)
        } else if value.eq_ignore_ascii_case("cookie") {
            Some(Self::Cookie)
        } else {
            None
        }
    }

    /// Returns the canonical annotation spelling for this parameter location.
    pub const fn as_str(self) -> &'static str {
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

#[cfg(test)]
mod tests;
