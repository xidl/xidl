//! Shared HIR annotation query helpers.

use std::convert::Infallible;

use crate::hir::{Annotation, AnnotationParams, annotation_name};

/// Returns `true` when `annotations` contains an annotation named `target` (ASCII case-insensitive).
pub fn has_annotation(annotations: &[Annotation], target: &str) -> bool {
    annotations.iter().any(|annotation| {
        annotation_name(annotation)
            .map(|name| name.eq_ignore_ascii_case(target))
            .unwrap_or(false)
    })
}

/// Finds the first annotation named `target` (ASCII case-insensitive).
pub fn find_annotation<'a>(annotations: &'a [Annotation], target: &str) -> Option<&'a Annotation> {
    annotations.iter().find(|annotation| {
        annotation_name(annotation)
            .map(|name| name.eq_ignore_ascii_case(target))
            .unwrap_or(false)
    })
}

/// Returns `true` when `annotations` contains `@optional`.
pub fn has_optional_annotation(annotations: &[Annotation]) -> bool {
    annotations.iter().any(|annotation| {
        matches!(annotation, Annotation::Optional { .. })
            || annotation_name(annotation)
                .map(|name| name.eq_ignore_ascii_case("optional"))
                .unwrap_or(false)
    })
}

impl Annotation {
    /// Returns `true` when this annotation is an unqualified match for `expected`.
    pub fn is_unqualified(&self, expected: &str) -> bool {
        !matches!(self, Self::ScopedName { name, .. } if name.is_root || name.name.len() != 1)
            && annotation_name(self).is_some_and(|name| name.eq_ignore_ascii_case(expected))
    }

    /// Reads compiler-collected triple-slash documentation, preserving Markdown line breaks.
    pub fn documentation(annotations: &[Self]) -> Option<String> {
        let Self::Builtin { params: Some(AnnotationParams::Raw(raw)), .. } =
            annotations.iter().find(|annotation| {
                matches!(annotation, Self::Builtin { name, .. } if name.eq_ignore_ascii_case("doc"))
            })?
        else {
            return None;
        };
        Self::parse_raw_doc(raw).filter(|text| !text.trim().is_empty())
    }

    fn parse_raw_doc(raw: &str) -> Option<String> {
        let text = raw.trim().strip_prefix('"')?.strip_suffix('"')?;
        let mut escaped = false;
        for character in text.chars() {
            if escaped {
                escaped = false;
            } else {
                match character {
                    '\\' => escaped = true,
                    '"' => return None,
                    _ => {}
                }
            }
        }
        (!escaped).then(|| Self::unescape_doc(text))
    }

    fn unescape_doc(value: &str) -> String {
        match unescape_zero_copy::unescape(Self::doc_escape_sequence, value) {
            Ok(text) => text.into_owned(),
            Err(never) => match never {},
        }
    }

    fn doc_escape_sequence(value: &str) -> Result<(char, &str), Infallible> {
        // Decode the compiler's quoting once, preserving literal Markdown escapes.
        Ok(unescape_zero_copy::default_escape_sequence(value).unwrap_or(('\\', value)))
    }
}
