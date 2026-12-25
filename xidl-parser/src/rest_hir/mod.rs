mod attr;
pub(crate) mod builtins;
mod collect;
pub(crate) mod diagnostics;
mod exceptions;
pub mod mapping;
mod model;
mod project;
pub(crate) mod project_params;
mod route;
pub mod semantics;
mod stream_errors;
#[cfg(test)]
mod tests;
mod types;
mod unions;
mod validate;

use crate::hir::VersionParameter;

pub use crate::hir::ParameterLocation as HttpParameterLocation;
pub use diagnostics::collect_diagnostics;
pub use mapping::is_byte_sequence;
pub use model::ProjectOptions;
pub use model::*;
pub use project::{project, project_with_options};
pub use semantics::{UpgradeMode, WebSocketCodec, WebSocketConfig};

pub(crate) type RestHirResult<T> = Result<T, String>;

/// Validates the transport-level shape of a declared API version parameter.
pub(crate) fn validate_version_parameter(parameter: &VersionParameter) -> RestHirResult<()> {
    validate::VersionParameterValidator::new(parameter).validate()
}

/// Validates one version value before it is carried on the wire.
pub(crate) fn validate_version_parameter_value(
    parameter: &VersionParameter,
    value: &str,
) -> RestHirResult<()> {
    validate::VersionParameterValidator::new(parameter).validate_value(value)
}
