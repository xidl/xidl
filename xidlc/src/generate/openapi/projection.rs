//! Public adapter for consumers of effective HTTP wire documentation.

use super::{OpenApiVersion, render_openapi_json, units::DocumentUnits};
use crate::error::IdlcResult;
use serde_json::Value;
use xidl_parser::{hir::ParserProperties, rest_hir::RestHirDocument};

/// Renders the existing HTTP schema/operation adapter without a file artifact.
pub struct OpenApiProjection;

impl OpenApiProjection {
    /// Reads documentation with the same annotation rules as XIDL generators.
    pub fn documentation(annotations: &[xidl_parser::hir::Annotation]) -> String {
        xidl_parser::hir::Annotation::documentation(annotations).unwrap_or_default()
    }

    /// Projects effective wire shapes, descriptions, security and HTTP errors.
    pub fn render(document: &RestHirDocument, props: &ParserProperties) -> IdlcResult<Value> {
        // Consumers can combine projections with other documents outside this call.
        let mut units = DocumentUnits::of(props)?;
        units.preserve_exports = true;
        render_openapi_json(&document.spec, document, &units, OpenApiVersion::Auto)
    }
}
