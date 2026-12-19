//! Caller-controlled identifiers, with URI template expansion of the wire version.

use crate::error::{IdlcError, IdlcResult};
use fluent_uri::UriRef;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use xidl_parser::hir::ParserProperties;

// RFC 6570 simple string expansion leaves the RFC 3986 unreserved characters intact.
const ENCODE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
const VERSION: &str = "{version}";

pub(super) struct IdTemplate<'a>(&'a str);

impl<'a> IdTemplate<'a> {
    pub(super) fn parse(template: &'a str) -> IdlcResult<Self> {
        if template.is_empty() {
            return Err(IdlcError::rpc("json-schema --id must not be empty"));
        }
        if template
            .split(VERSION)
            .any(|part| part.contains(['{', '}']))
        {
            return Err(IdlcError::rpc(
                "json-schema --id only accepts the {version} placeholder",
            ));
        }
        Ok(Self(template))
    }

    pub(super) fn render(
        &self,
        version: Option<&str>,
        props: &ParserProperties,
    ) -> IdlcResult<String> {
        let id = match (version, self.0.contains(VERSION)) {
            (None, false) => self.0.to_owned(),
            (None, true) => {
                return Err(IdlcError::rpc(
                    "json-schema --id cannot contain {version} for an unversioned contract",
                ));
            }
            (Some(_), false) => {
                return Err(IdlcError::rpc(
                    "json-schema --id requires {version} for a versioned contract",
                ));
            }
            (Some(version), true) => {
                let value = props
                    .get("version_map")
                    .and_then(|map| map["versions"].as_array())
                    .and_then(|versions| versions.iter().find(|entry| entry["id"] == version))
                    .and_then(|entry| entry["value"].as_str())
                    .ok_or_else(|| {
                        IdlcError::rpc(format!(
                            "json-schema --id: no wire value for version '{version}'"
                        ))
                    })?;
                self.0
                    .replace(VERSION, &utf8_percent_encode(value, ENCODE).to_string())
            }
        };
        let uri = UriRef::parse(id.as_str()).map_err(|err| {
            IdlcError::rpc(format!("json-schema --id: invalid URI reference: {err}"))
        })?;
        if uri.fragment().is_some_and(|fragment| !fragment.is_empty()) {
            return Err(IdlcError::rpc(
                "json-schema --id cannot contain a nonempty fragment",
            ));
        }
        Ok(id)
    }
}
