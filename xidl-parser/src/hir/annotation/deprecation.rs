//! Shared `@deprecated` semantics for all targets.

use crate::annotations::DeprecatedTimestamp;
use crate::hir::{Annotation, annotation_name, annotation_params, normalize_annotation_params};
use serde::{Deserialize, Serialize};

/// Parsed `@deprecated` metadata shared across IDL codegen targets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeprecatedInfo {
    /// Whether the declaration is marked deprecated.
    pub deprecated: bool,
    /// Optional normalized UTC timestamp for `since`.
    pub since: Option<String>,
    /// Optional normalized UTC timestamp for `after`.
    pub after: Option<String>,
}

impl DeprecatedInfo {
    /// The human-readable note every target renders for this deprecation.
    pub fn note(&self) -> String {
        match self.detail() {
            Some(detail) => format!("Deprecated. {detail}"),
            None => String::from("Deprecated."),
        }
    }

    /// The description line recording one deprecated enumerator, for targets
    /// whose enum values carry no per-value deprecation flag.
    pub fn enumerator_note(&self, wire_name: &str) -> String {
        let mut note = format!("`{wire_name}` is deprecated");
        if let Some(since) = &self.since {
            note.push_str(&format!(" since {since}"));
        }
        if let Some(after) = &self.after {
            note.push_str(&format!(" after {after}"));
        }
        note.push('.');
        note
    }

    /// The `since`/`after` sentences, when either was declared.
    fn detail(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(since) = &self.since {
            parts.push(format!("Since {since}."));
        }
        if let Some(after) = &self.after {
            parts.push(format!("After {after}."));
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// Parses `@deprecated` metadata from a declaration's annotations.
pub fn deprecated_info(annotations: &[Annotation]) -> Result<Option<DeprecatedInfo>, String> {
    let annotation = annotations.iter().find(|annotation| {
        annotation_name(annotation)
            .map(|name| name.eq_ignore_ascii_case("deprecated"))
            .unwrap_or(false)
    });
    let Some(annotation) = annotation else {
        return Ok(None);
    };
    let mut since = None;
    let mut after = None;
    if let Some(params) = annotation_params(annotation) {
        let params = normalize_annotation_params(params);
        if let Some(value) = params.get("value") {
            since =
                Some(DeprecatedTimestamp::normalize(value, false).map_err(|err| err.to_string())?);
        }
        if let Some(value) = params.get("since") {
            since =
                Some(DeprecatedTimestamp::normalize(value, false).map_err(|err| err.to_string())?);
        }
        if let Some(value) = params.get("after") {
            after =
                Some(DeprecatedTimestamp::normalize(value, true).map_err(|err| err.to_string())?);
        }
    }
    if let (Some(since), Some(after)) = (&since, &after) {
        DeprecatedTimestamp::validate_range(since, after).map_err(|err| err.to_string())?;
    }
    Ok(Some(DeprecatedInfo {
        deprecated: true,
        since,
        after,
    }))
}

/// The deprecation that applies to a declaration: its own annotation when
/// present, else the nearest enclosing one. Levels run from the declaration
/// outward (member, type, module), so the most specific annotation wins.
pub fn effective_deprecated(levels: &[&[Annotation]]) -> Result<Option<DeprecatedInfo>, String> {
    for annotations in levels {
        if let Some(info) = deprecated_info(annotations)? {
            return Ok(Some(info));
        }
    }
    Ok(None)
}
