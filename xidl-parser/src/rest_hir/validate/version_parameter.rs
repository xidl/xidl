//! Wire-name collision checks for version parameters and request headers.

use crate::hir::{HttpParameterLocation, VersionParameter};
use crate::rest_hir::semantics::HttpSecurityRequirement;
use crate::rest_hir::{HttpException, HttpInterface, HttpOperation};

use super::RestHirResult;

impl HttpParameterLocation {
    fn valid_name(self, name: &str) -> bool {
        match self {
            Self::Header | Self::Cookie => http::HeaderName::from_bytes(name.as_bytes()).is_ok(),
            Self::Query => !name.is_empty() && !name.chars().any(char::is_control),
        }
    }
}

impl VersionParameter {
    pub(crate) fn validate(&self) -> RestHirResult<()> {
        if !self.location.valid_name(&self.name) {
            return Err(format!(
                "invalid {} parameter name {:?}",
                self.location.as_str(),
                self.name
            ));
        }
        if self.location == HttpParameterLocation::Header {
            let name = self.name.to_ascii_lowercase();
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
                    self.name
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_value(&self, value: &str) -> RestHirResult<()> {
        if self.location == HttpParameterLocation::Header {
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

    pub(in crate::rest_hir) fn validate_interfaces(
        &self,
        interfaces: &[HttpInterface],
        exceptions: &[HttpException],
    ) -> RestHirResult<()> {
        for interface in interfaces {
            for operation in &interface.operations {
                self.validate_operation(&interface.name, operation)?;
                if self.location == HttpParameterLocation::Header {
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
        if self.location.names_equal(name, &self.name) {
            return Err(format!(
                "response header '{name}' on '{owner}' conflicts with the fixed @version header '{}'",
                self.name
            ));
        }
        Ok(())
    }

    fn conflicts_with(&self, location: HttpParameterLocation, name: &str) -> bool {
        (location == self.location && location.names_equal(name, &self.name))
            || (self.location == HttpParameterLocation::Cookie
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
                        self.name,
                        self.location.as_str()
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
                        self.name
                    ));
                }
            }
        }
        Ok(())
    }
}
