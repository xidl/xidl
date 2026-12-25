//! HTTP `@http` status code parsing for operations and exceptions.

use crate::hir;

/// Distinguishes operation success statuses (`200..=299`) from exception statuses (`300..=599`).
pub(crate) enum StatusSite {
    /// `@http(<2xx>)` applied to an HTTP operation.
    Operation,
    /// `@http(<3xx-5xx>)` applied to an HTTP exception declaration.
    Exception,
}

impl StatusSite {
    /// Reads and validates an explicit `@http` status code for this site.
    pub(crate) fn read(
        self,
        annotations: &[hir::Annotation],
        ident: &str,
    ) -> Result<Option<u16>, String> {
        let (site, range) = match self {
            Self::Operation => ("operation", 200..=299),
            Self::Exception => ("exception", xidl_http::EXCEPTION_STATUS_RANGE),
        };
        let mut statuses = annotations
            .iter()
            .filter(|annotation| hir::annotation_name(annotation) == Some("http"));
        let Some(annotation) = statuses.next() else {
            return Ok(None);
        };
        if matches!(self, Self::Operation) && statuses.next().is_some() {
            return Err(format!("{site} '{ident}': duplicate @http status"));
        }
        let params = hir::annotation_params(annotation)
            .ok_or_else(|| format!("{site} '{ident}': @http requires one integer status"))?;
        let literal = match self {
            Self::Operation => Self::operation_literal(params),
            // Exception annotations accept normalized named and positional forms.
            Self::Exception => {
                let mut values = hir::normalize_annotation_params(params);
                values
                    .remove("status")
                    .or_else(|| values.remove("value"))
                    .ok_or_else(|| "requires one integer status".to_string())
            }
        }
        .map_err(|reason| format!("{site} '{ident}': @http {reason}"))?;
        let status = literal.trim().parse::<u16>().map_err(|_| {
            format!("{site} '{ident}': @http requires an integer status, got '{literal}'")
        })?;
        if !range.contains(&status) {
            return Err(format!(
                "{site} '{ident}': @http status {status} must be in {range:?}"
            ));
        }
        Ok(Some(status))
    }

    fn operation_literal(params: &hir::AnnotationParams) -> Result<String, String> {
        let expr = match params {
            hir::AnnotationParams::Raw(raw) => {
                let raw = crate::annotations::RawArguments::without_comments(raw);
                return match raw.split_once('=') {
                    Some((key, value)) if key.trim().eq_ignore_ascii_case("status") => {
                        Ok(value.trim().to_owned())
                    }
                    None => Ok(raw.trim().to_owned()),
                    _ => Err("requires one integer status".into()),
                };
            }
            hir::AnnotationParams::ConstExpr(expr) => Some(expr),
            hir::AnnotationParams::Params(values) => match values.as_slice() {
                [param] if param.ident.eq_ignore_ascii_case("status") => param.value.as_ref(),
                _ => None,
            },
            _ => None,
        }
        .ok_or("requires one integer status")?;
        match expr {
            hir::ConstExpr::Literal(hir::Literal::IntegerLiteral(value)) => Ok(value.0.clone()),
            _ => Err(format!(
                "requires an integer status, got '{}'",
                expr.render_annotation()
            )),
        }
    }
}
