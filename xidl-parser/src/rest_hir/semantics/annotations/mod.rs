use crate::hir;
use std::collections::HashMap;

use super::annotation_parse::render_const_expr;

#[cfg(test)]
mod tests;

pub use crate::hir::{
    annotation_name, annotation_params, find_annotation, has_annotation, has_optional_annotation,
};

/// Normalizes REST annotation parameters with the shared HIR argument rules.
///
/// REST expression values keep their established snake-cased scoped names.
pub fn normalize_annotation_params(params: &hir::AnnotationParams) -> HashMap<String, String> {
    params.normalize_with(&render_const_expr)
}

/// Resolves the effective MIME media type for `@request` or `@response` annotations.
pub fn effective_media_type(
    interface_annotations: &[hir::Annotation],
    method_annotations: &[hir::Annotation],
    target: &str,
) -> Option<String> {
    annotation_value(method_annotations, target)
        .or_else(|| annotation_value(interface_annotations, target))
        .and_then(|value| {
            let mime = if target.eq_ignore_ascii_case("request") {
                request_media_type_token_to_mime(&value)
            } else {
                media_type_token_to_mime(&value)
            };
            mime.map(str::to_string)
        })
}

pub(crate) fn annotation_value(annotations: &[hir::Annotation], target: &str) -> Option<String> {
    annotations.iter().find_map(|annotation| {
        let name = annotation_name(annotation)?;
        if !name.eq_ignore_ascii_case(target) {
            return None;
        }
        let params = annotation_params(annotation)?;
        let params = normalize_annotation_params(params);
        params.get("value").cloned().or_else(|| {
            media_type_param_keys(target)
                .iter()
                .find_map(|key| params.get(&key.to_ascii_lowercase()).cloned())
        })
    })
}

/// Translates a `@request` format token into its canonical HTTP media type,
/// or `None` when the token is not one of `json`, `urlencoded`, `msgpack`,
/// or `multipart`.
pub(crate) fn request_media_type_token_to_mime(token: &str) -> Option<&'static str> {
    if token.eq_ignore_ascii_case("multipart") {
        Some(xidl_http::MIME_MULTIPART_FORM_DATA)
    } else {
        media_type_token_to_mime(token)
    }
}

/// Translates a `@response` format token into its canonical HTTP media type,
/// or `None` when the token is not one of `json`, `urlencoded`, or `msgpack`.
pub(crate) fn media_type_token_to_mime(token: &str) -> Option<&'static str> {
    if token.eq_ignore_ascii_case("json") {
        Some(xidl_http::MIME_JSON)
    } else if token.eq_ignore_ascii_case("urlencoded") {
        Some(xidl_http::MIME_FORM_URLENCODED)
    } else if token.eq_ignore_ascii_case("msgpack") {
        Some(xidl_http::MIME_MSGPACK)
    } else {
        None
    }
}

fn media_type_param_keys(target: &str) -> &'static [&'static str] {
    if target.eq_ignore_ascii_case("request") || target.eq_ignore_ascii_case("response") {
        &["format"]
    } else {
        &[]
    }
}
