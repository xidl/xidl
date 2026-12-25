use crate::error::{IdlcError, IdlcResult};
use xidl_parser::hir::{self, DeprecatedInfo, deprecated_info};

/// TypeScript JSDoc formatting for `@deprecated` metadata.
pub(crate) trait DeprecatedJsDoc {
    /// Renders the JSDoc `@deprecated` tag line for TypeScript surfaces.
    fn jsdoc_tag(&self) -> String;
}

impl DeprecatedJsDoc for DeprecatedInfo {
    fn jsdoc_tag(&self) -> String {
        let mut parts = Vec::new();
        if let Some(since) = &self.since {
            parts.push(format!("Since {since}."));
        }
        if let Some(after) = &self.after {
            parts.push(format!("After {after}."));
        }
        if parts.is_empty() {
            String::from("@deprecated")
        } else {
            format!("@deprecated {}", parts.join(" "))
        }
    }
}

/// Documentation lines followed by the JSDoc `@deprecated` tag when the
/// declaration carries `@deprecated` (its own or inherited from its module).
pub(crate) fn ts_doc_lines(annotations: &[hir::Annotation]) -> IdlcResult<Vec<String>> {
    let mut lines = crate::generate::utils::doc::js_doc_lines(
        hir::Annotation::documentation(annotations).as_deref(),
    );
    lines.extend(ts_deprecation(annotations)?.map(|info| info.jsdoc_tag()));
    Ok(lines)
}

/// The `@deprecated` declared on a TypeScript-facing declaration.
pub(crate) fn ts_deprecation(
    annotations: &[hir::Annotation],
) -> IdlcResult<Option<DeprecatedInfo>> {
    deprecated_info(annotations).map_err(|reason| IdlcError::rpc(format!("@deprecated: {reason}")))
}
