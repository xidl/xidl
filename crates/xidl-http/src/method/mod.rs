use serde::{Deserialize, Serialize};

/// HTTP verbs supported by xidl REST contracts and runtimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HttpMethod {
    /// HTTP GET method.
    Get,
    /// HTTP POST method.
    Post,
    /// HTTP PUT method.
    Put,
    /// HTTP PATCH method.
    Patch,
    /// HTTP DELETE method.
    Delete,
    /// HTTP HEAD method.
    Head,
    /// HTTP OPTIONS method.
    Options,
}

impl HttpMethod {
    /// Returns the uppercase HTTP method token (e.g. `"GET"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
        }
    }

    /// Returns the lowercase HTTP method name (e.g. `"get"`).
    pub const fn as_lower_str(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Post => "post",
            Self::Put => "put",
            Self::Patch => "patch",
            Self::Delete => "delete",
            Self::Head => "head",
            Self::Options => "options",
        }
    }

    /// Parses an HTTP method token, ignoring ASCII case.
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("get") {
            Some(Self::Get)
        } else if value.eq_ignore_ascii_case("post") {
            Some(Self::Post)
        } else if value.eq_ignore_ascii_case("put") {
            Some(Self::Put)
        } else if value.eq_ignore_ascii_case("patch") {
            Some(Self::Patch)
        } else if value.eq_ignore_ascii_case("delete") {
            Some(Self::Delete)
        } else if value.eq_ignore_ascii_case("head") {
            Some(Self::Head)
        } else if value.eq_ignore_ascii_case("options") {
            Some(Self::Options)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
