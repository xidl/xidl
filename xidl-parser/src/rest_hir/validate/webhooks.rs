//! Validation for `@webhooks` publication contracts across a REST document.

use std::collections::HashSet;

use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::rest_hir::{HttpInterface, HttpOperationPublication, RestHirResult};

/// Validates HTTP webhook publication contracts across all interfaces in a document.
pub(crate) struct WebhookValidator;

impl WebhookValidator {
    /// Validates webhook rules across `interfaces`, returning the first failure.
    pub(crate) fn validate(interfaces: &[HttpInterface]) -> RestHirResult<()> {
        let mut bag = DiagnosticBag::new();
        Self::validate_into(interfaces, &mut bag);
        if let Some(first) = bag.first_error() {
            return Err(first.message.clone());
        }
        Ok(())
    }

    /// Collects every webhook publication violation across `interfaces` into `bag`.
    pub(crate) fn validate_into(interfaces: &[HttpInterface], bag: &mut DiagnosticBag) {
        let mut seen_ids = HashSet::<String>::new();
        for interface in interfaces {
            for operation in &interface.operations {
                if operation.meta.publication != HttpOperationPublication::Webhook {
                    continue;
                }
                let key = &operation.meta.operation_id;
                if !operation.http.request.path.is_empty() {
                    bag.push(
                        Diagnostic::error(
                            DiagnosticCode::ProtocolError,
                            0..0,
                            format!(
                                "xidl rest_hir: webhook '{key}' has path parameters without a Paths Object template; webhook keys are operation identifiers"
                            ),
                        )
                        .with_location(key.clone()),
                    );
                }
                if !seen_ids.insert(key.clone()) {
                    bag.push(
                        Diagnostic::error(
                            DiagnosticCode::ProtocolError,
                            0..0,
                            format!("xidl rest_hir: duplicate webhook operationId '{key}'"),
                        )
                        .with_location(key.clone()),
                    );
                }
            }
        }
    }
}
