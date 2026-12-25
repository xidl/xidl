//! Raw annotation-argument text handling: `key = value` splitting,
//! quote/escape normalization and const-expression rendering.

pub(super) fn parse_raw_annotation_params(raw: &str) -> Vec<(String, String)> {
    let raw = crate::annotations::RawArguments::without_comments(raw);
    crate::annotations::RawArguments::split(&raw, ',')
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .map(|part| {
            if let Some((key, value)) = part.split_once('=') {
                (
                    key.trim().to_string(),
                    crate::annotations::RawArguments::unquote_unescape(value),
                )
            } else {
                (
                    "value".to_string(),
                    crate::annotations::RawArguments::unquote_unescape(part),
                )
            }
        })
        .collect()
}

pub(crate) fn trim_annotation_quotes(value: &str) -> Option<String> {
    crate::annotations::RawArguments::trim_quotes(value)
}

impl super::VersionParameter {
    pub(crate) fn parse(params: &super::AnnotationParams) -> Result<Self, String> {
        use super::{AnnotationParams, ConstExpr, Literal, ParameterLocation};
        let valid_shape = match params {
            AnnotationParams::Params(values) => {
                values.len() == 2
                    && values.iter().all(|param| {
                        matches!(
                            param.value,
                            Some(ConstExpr::Literal(Literal::StringLiteral(_)))
                        )
                    })
            }
            AnnotationParams::Raw(raw) => {
                let raw = crate::annotations::RawArguments::without_comments(raw);
                let parts = crate::annotations::RawArguments::split(&raw, ',');
                parts.len() == 2 && parts.iter().all(|part| {
                    let pair = crate::annotations::RawArguments::split(part, '=');
                    matches!(pair.as_slice(), [_, value] if value.starts_with('"') && value.ends_with('"'))
                })
            }
            _ => false,
        };
        if !valid_shape {
            return Err("requires exactly in=... and name=... string arguments".to_string());
        }
        let values = super::normalize_annotation_params(params);
        if values.len() != 2 || values.keys().any(|key| key != "in" && key != "name") {
            return Err(
                "requires exactly in=... and name=... without duplicate arguments".to_string(),
            );
        }
        let location = values
            .get("in")
            .and_then(|value| ParameterLocation::parse(value))
            .ok_or_else(|| "in must be one of header|query|cookie".to_string())?;
        let name = values
            .get("name")
            .cloned()
            .ok_or_else(|| "requires non-empty name=...".to_string())?;
        Ok(Self { location, name })
    }
}
