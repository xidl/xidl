mod annotation_parse;
mod annotations;
mod cors;
mod security;
mod source;
pub(crate) use source::SourceBinding;
mod status;
pub(crate) use status::StatusSite;
mod stream;
mod upgrade;

#[cfg(test)]
mod tests;

use crate::hir;

pub use self::annotations::{
    annotation_name, annotation_params, effective_media_type, find_annotation, has_annotation,
    has_optional_annotation, normalize_annotation_params,
};
pub use self::cors::{HttpCorsProfile, effective_cors};
pub use self::security::{
    HttpSecurityOrigin, HttpSecurityProfile, HttpSecurityRequirement, effective_security,
    effective_security_with_origin,
};
pub use self::stream::{HttpStreamCodec, HttpStreamConfig, HttpStreamKind, http_stream_config};
pub use self::upgrade::{
    UpgradeMode, WebSocketCodec, WebSocketConfig, classify_upgrade_protocol, parse_duration_ms,
    parse_upgrade_protocol, parse_websocket_config, validate_websocket_subprotocol,
};
pub use crate::hir::{DeprecatedInfo, deprecated_info, effective_deprecated};

/// Validates HTTP CORS, deprecation, security, and media-type annotations on `target`.
pub fn validate_http_annotations(
    target: &str,
    annotations: &[hir::Annotation],
) -> Result<(), String> {
    let _ = cors::collect_cors(annotations).map_err(|err| format!("{target}: {err}"))?;
    let _ = deprecated_info(annotations).map_err(|err| format!("{target}: {err}"))?;
    let _ = security::collect_security(annotations).map_err(|err| format!("{target}: {err}"))?;
    validate_rest_media_types(target, annotations)?;
    Ok(())
}

fn validate_rest_media_types(target: &str, annotations: &[hir::Annotation]) -> Result<(), String> {
    for annotation in annotations {
        let Some(name) = annotation_name(annotation) else {
            continue;
        };
        let canonical = if name.eq_ignore_ascii_case("request") {
            Some("request")
        } else if name.eq_ignore_ascii_case("response") {
            Some("response")
        } else {
            None
        };
        let Some(canonical) = canonical else {
            continue;
        };
        let Some(value) =
            annotations::annotation_value(std::slice::from_ref(annotation), canonical)
        else {
            continue;
        };
        let supported = if canonical == "request" {
            annotations::request_media_type_token_to_mime(&value).is_some()
        } else {
            annotations::media_type_token_to_mime(&value).is_some()
        };
        if supported {
            continue;
        }
        let expected = if canonical == "request" {
            "'json', 'urlencoded', 'msgpack', or 'multipart'"
        } else {
            "'json', 'urlencoded', or 'msgpack'"
        };
        return Err(format!(
            "{target}: unsupported @{name}(\"{value}\") format, expected {expected}"
        ));
    }
    Ok(())
}
