//! HTTP annotation parsing shared by lint and REST projection.

pub(crate) mod cors;
pub(crate) mod upgrade;

use crate::hir;

/// Parses the HTTP status required on an exception by `@http(<status>)`.
pub fn http_exception_status(annotations: &[hir::Annotation], ident: &str) -> Result<u16, String> {
    const HINT: &str = "(e.g. @http(412) or @http(status = 412))";
    let params = http_params(annotations).ok_or_else(|| {
        format!("exception '{ident}': @http <status> is required for the HTTP error channel {HINT}")
    })?;
    let params = hir::normalize_annotation_params(params);
    let raw = params
        .get("status")
        .or_else(|| params.get("value"))
        .ok_or_else(|| format!("exception '{ident}': @http requires an integer status {HINT}"))?;
    let status: u16 = raw.trim().parse().map_err(|_| {
        format!("exception '{ident}': @http status '{raw}' is not an integer {HINT}")
    })?;
    if !(300..=599).contains(&status) {
        return Err(format!(
            "exception '{ident}': @http status {status} must be in 300..=599; success responses belong to the return type"
        ));
    }
    Ok(status)
}

fn http_params(annotations: &[hir::Annotation]) -> Option<&hir::AnnotationParams> {
    annotations.iter().find_map(|annotation| {
        (hir::annotation_name(annotation).and_then(crate::annotations::AnnotationKind::from_name)
            == Some(crate::annotations::AnnotationKind::Http))
        .then(|| hir::annotation_params(annotation))
        .flatten()
    })
}
