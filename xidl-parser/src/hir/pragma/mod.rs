use super::trim_annotation_quotes;
use serde::{Deserialize, Serialize};

/// Preprocessor `#pragma` directives recognized by the IDL compiler.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Pragma {
    /// Unrecognized or pass-through `#pragma` directive preserved verbatim.
    Custom(CustomPragma),
    /// Target package name declared via `#pragma xidlc package ...`.
    XidlcPackage(String),
    /// Contract version declared via `#pragma xidlc version ...` or legacy `#pragma xidlc openapi version ...`.
    #[serde(alias = "XidlcOpenApiVersion")]
    XidlcVersion(String),
    /// Service endpoint metadata declared via `#pragma xidlc service ...` or legacy `#pragma xidlc openapi service ...`.
    #[serde(alias = "XidlcOpenApiService")]
    XidlcService {
        /// Base URL for the service endpoint.
        base_url: String,
        /// Optional human-readable service description.
        description: Option<String>,
    },
}

/// Raw directive and optional argument for an unrecognized `#pragma`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct CustomPragma {
    /// Preprocessor directive token, such as `#pragma`.
    pub directive: String,
    /// Raw argument text following the directive, if present.
    pub argument: Option<String>,
}

pub(crate) fn parse_xidlc_pragma(call: &crate::typed_ast::PreprocCall) -> Option<Pragma> {
    let directive = call.directive.0.as_str();
    if !directive.eq_ignore_ascii_case("#pragma") {
        return None;
    }

    let Some(arg) = call.argument.as_ref().map(|arg| arg.0.as_str()) else {
        return Some(Pragma::Custom(CustomPragma::from(call)));
    };
    let mut parts = arg.split_whitespace();
    let Some(namespace) = parts.next() else {
        return Some(Pragma::Custom(CustomPragma::from(call)));
    };
    if !namespace.eq_ignore_ascii_case("xidlc") {
        return Some(Pragma::Custom(CustomPragma::from(call)));
    }

    let Some(token) = parts.next() else {
        return Some(Pragma::Custom(CustomPragma::from(call)));
    };
    let rest = parts.collect::<Vec<_>>().join(" ");
    if token.eq_ignore_ascii_case("package") {
        return Some(if rest.is_empty() {
            Pragma::Custom(CustomPragma::from(call))
        } else {
            Pragma::XidlcPackage(trim_pragma_value(&rest))
        });
    }
    if token.eq_ignore_ascii_case("version") {
        return Some(if rest.is_empty() {
            Pragma::Custom(CustomPragma::from(call))
        } else {
            Pragma::XidlcVersion(trim_pragma_value(&rest))
        });
    }
    if token.eq_ignore_ascii_case("service") {
        return Some(
            parse_pragma_service(&rest)
                .map(|(base_url, description)| Pragma::XidlcService {
                    base_url,
                    description,
                })
                .unwrap_or_else(|| Pragma::Custom(CustomPragma::from(call))),
        );
    }
    if token.eq_ignore_ascii_case("openapi") {
        return Some(
            parse_nested_openapi_pragma(&rest)
                .unwrap_or_else(|| Pragma::Custom(CustomPragma::from(call))),
        );
    }

    Some(Pragma::Custom(CustomPragma::from(call)))
}

pub(crate) fn trim_pragma_value(value: &str) -> String {
    let value = value.trim().trim_start_matches('=').trim();
    trim_annotation_quotes(value).unwrap_or_else(|| value.to_string())
}

fn parse_nested_openapi_pragma(rest: &str) -> Option<Pragma> {
    let mut nested = rest.split_whitespace();
    let token = nested.next()?;
    let nested_rest = nested.collect::<Vec<_>>().join(" ");
    if token.eq_ignore_ascii_case("version") && !nested_rest.is_empty() {
        return Some(Pragma::XidlcVersion(trim_pragma_value(&nested_rest)));
    }
    if token.eq_ignore_ascii_case("service") {
        return parse_pragma_service(&nested_rest).map(|(base_url, description)| {
            Pragma::XidlcService {
                base_url,
                description,
            }
        });
    }
    None
}

fn parse_pragma_service(value: &str) -> Option<(String, Option<String>)> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }

    let (base_url, remainder) = if value.starts_with('"') || value.starts_with('\'') {
        let quote = value.chars().next()?;
        let end = value.char_indices().skip(1).find(|(_, ch)| *ch == quote)?.0;
        (value[1..end].to_string(), value[end + 1..].trim())
    } else {
        let mut parts = value.splitn(2, char::is_whitespace);
        (parts.next()?.to_string(), parts.next().unwrap_or("").trim())
    };

    let description = (!remainder.is_empty()).then(|| trim_pragma_value(remainder));
    Some((base_url, description))
}

impl From<&crate::typed_ast::PreprocCall> for CustomPragma {
    fn from(value: &crate::typed_ast::PreprocCall) -> Self {
        Self {
            directive: value.directive.0.clone(),
            argument: value.argument.as_ref().map(|arg| arg.0.clone()),
        }
    }
}

#[cfg(test)]
mod tests;
