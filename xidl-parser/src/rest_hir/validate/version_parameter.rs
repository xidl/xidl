//! Wire-name collision checks for version parameters and request headers.

use crate::hir::VersionParameter;
use crate::rest_hir::semantics::HttpSecurityRequirement;
use crate::rest_hir::{HttpException, HttpInterface, HttpOperation, HttpParameterLocation};

use super::RestHirResult;

/// Validates HTTP wire-name rules and collisions for a declared `@version` parameter.
pub(crate) struct VersionParameterValidator<'a>(&'a VersionParameter);

impl<'a> VersionParameterValidator<'a> {
    /// Creates a validator for `parameter`.
    pub(crate) fn new(parameter: &'a VersionParameter) -> Self {
        Self(parameter)
    }

    fn valid_name(location: HttpParameterLocation, name: &str) -> bool {
        match location {
            HttpParameterLocation::Header | HttpParameterLocation::Cookie => {
                http::HeaderName::from_bytes(name.as_bytes()).is_ok()
            }
            HttpParameterLocation::Query => !name.is_empty() && !name.chars().any(char::is_control),
        }
    }

    pub(crate) fn validate(&self) -> RestHirResult<()> {
        if !Self::valid_name(self.0.location, &self.0.name) {
            return Err(format!(
                "invalid {} parameter name {:?}",
                self.0.location.as_str(),
                self.0.name
            ));
        }
        if self.0.location == HttpParameterLocation::Header {
            let name = self.0.name.to_ascii_lowercase();
            if matches!(
                name.as_str(),
                "accept"
                    | "content-type"
                    | "content-length"
                    | "content-encoding"
                    | "content-range"
                    | "transfer-encoding"
                    | "host"
                    | "connection"
                    | "upgrade"
                    | "trailer"
                    | "te"
                    | "cookie"
                    | "set-cookie"
            ) || name.starts_with("sec-websocket-")
            {
                return Err(format!(
                    "version header {:?} is reserved for HTTP transport metadata",
                    self.0.name
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_value(&self, value: &str) -> RestHirResult<()> {
        if self.0.location == HttpParameterLocation::Header {
            if value.trim_matches([' ', '\t']) != value {
                return Err(
                    "version header value cannot start or end with HTTP whitespace".to_string(),
                );
            }
            let header = http::HeaderValue::from_str(value)
                .map_err(|error| format!("invalid version header value: {error}"))?;
            header
                .to_str()
                .map_err(|error| format!("version header value must be visible ASCII: {error}"))?;
        }
        Ok(())
    }

    pub(crate) fn validate_interfaces(
        &self,
        interfaces: &[HttpInterface],
        exceptions: &[HttpException],
    ) -> RestHirResult<()> {
        for interface in interfaces {
            for operation in &interface.operations {
                self.validate_operation(&interface.name, operation)?;
                if self.0.location == HttpParameterLocation::Header {
                    for binding in &operation.http.response.header {
                        self.validate_response_header(&binding.wire_name, &operation.meta.name)?;
                    }
                    for reference in &operation.meta.raises {
                        if let Some(exception) = exceptions.iter().find(|exception| {
                            exception.ident == reference.ident
                                && exception.module_path == reference.module_path
                        }) {
                            for member in &exception.headers {
                                self.validate_response_header(&member.wire_name, &exception.ident)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_response_header(&self, name: &str, owner: &str) -> RestHirResult<()> {
        if self.0.location.names_equal(name, &self.0.name) {
            return Err(format!(
                "response header '{name}' on '{owner}' conflicts with the fixed @version header '{}'",
                self.0.name
            ));
        }
        Ok(())
    }

    fn conflicts_with(&self, location: HttpParameterLocation, name: &str) -> bool {
        (location == self.0.location && location.names_equal(name, &self.0.name))
            || (self.0.location == HttpParameterLocation::Cookie
                && location == HttpParameterLocation::Header
                && name.eq_ignore_ascii_case("Cookie"))
    }

    fn validate_operation(
        &self,
        interface_name: &str,
        operation: &HttpOperation,
    ) -> RestHirResult<()> {
        for (location, bindings) in [
            (
                HttpParameterLocation::Header,
                &operation.http.request.header,
            ),
            (HttpParameterLocation::Query, &operation.http.request.query),
            (
                HttpParameterLocation::Cookie,
                &operation.http.request.cookie,
            ),
        ] {
            for binding in bindings {
                if self.conflicts_with(location, &binding.wire_name) {
                    return Err(format!(
                        "operation '{}' in interface '{interface_name}' binds {} parameter '{}' in conflict with the @version parameter ('{}' in {})",
                        operation.meta.name,
                        location.as_str(),
                        binding.source_param,
                        self.0.name,
                        self.0.location.as_str()
                    ));
                }
            }
        }
        if let Some(security) = &operation.meta.security {
            for requirement in &security.requirements {
                let (location, name) = match requirement {
                    HttpSecurityRequirement::ApiKey { location, name } => {
                        (*location, name.as_str())
                    }
                    HttpSecurityRequirement::HttpBasic | HttpSecurityRequirement::HttpBearer => {
                        (HttpParameterLocation::Header, "Authorization")
                    }
                };
                if self.conflicts_with(location, name) {
                    return Err(format!(
                        "operation '{}' in interface '{interface_name}' uses {} authentication conflicting with the @version parameter ('{}'); the pinned version would overwrite the credential",
                        operation.meta.name,
                        location.as_str(),
                        self.0.name
                    ));
                }
            }
        }
        Ok(())
    }
}
