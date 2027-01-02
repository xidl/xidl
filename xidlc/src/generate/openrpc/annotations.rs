use serde_json::{Value, json};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::JsonRpcMethodKind;

use crate::generate::utils::doc_lines_from_annotations;

#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) enum StreamKind {
    Server,
    Client,
    Bidi,
}

impl StreamKind {
    pub(super) fn from_method_kind(kind: JsonRpcMethodKind) -> Option<Self> {
        match kind {
            JsonRpcMethodKind::Unary => None,
            JsonRpcMethodKind::ServerStream | JsonRpcMethodKind::StreamSource => Some(Self::Server),
            JsonRpcMethodKind::ClientStream => Some(Self::Client),
            JsonRpcMethodKind::BidiStream => Some(Self::Bidi),
        }
    }

    pub(super) fn extension_direct(self) -> Value {
        json!({
            "mode": self.mode_name(),
            "codec": "json",
            "delivery": "direct",
        })
    }

    fn mode_name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Client => "client",
            Self::Bidi => "bidi",
        }
    }
}

pub(super) struct OpenRpcAnnotations;

impl OpenRpcAnnotations {
    pub(super) fn doc_text(annotations: &[hir::Annotation]) -> Option<String> {
        let lines = doc_lines_from_annotations(annotations);
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    pub(super) fn is_oneway(annotations: &[hir::Annotation]) -> bool {
        annotations.iter().any(|ann| match ann {
            hir::Annotation::Oneway { value } => !value
                .as_deref()
                .is_some_and(|raw| raw.trim().eq_ignore_ascii_case("false")),
            _ => hir::annotation_name(ann).is_some_and(|name| name.eq_ignore_ascii_case("oneway")),
        })
    }

    pub(super) fn deprecated_info(annotations: &[hir::Annotation]) -> Option<hir::DeprecatedInfo> {
        hir::deprecated_info(annotations).ok().flatten()
    }

    pub(super) fn effective_deprecated(
        levels: &[&[hir::Annotation]],
    ) -> Option<hir::DeprecatedInfo> {
        hir::effective_deprecated(levels).ok().flatten()
    }

    pub(super) fn merge_deprecation_note(
        description: Option<String>,
        deprecated: Option<&hir::DeprecatedInfo>,
    ) -> Option<String> {
        let note = deprecated
            .filter(|info| info.since.is_some() || info.after.is_some())
            .map(hir::DeprecatedInfo::note);
        match (description, note) {
            (Some(text), Some(note)) => Some(format!("{text}\n\n{note}")),
            (Some(text), None) => Some(text),
            (None, Some(note)) => Some(note),
            (None, None) => None,
        }
    }

    pub(super) fn apply_doc_and_deprecation(
        mut schema: Value,
        doc: Option<String>,
        deprecated: Option<&hir::DeprecatedInfo>,
    ) -> Value {
        let description = Self::merge_deprecation_note(doc, deprecated);
        if let Value::Object(ref mut map) = schema {
            if let Some(text) = description.filter(|value| !value.is_empty())
                && !map.contains_key("description")
            {
                map.insert("description".to_string(), Value::String(text));
            }
            if deprecated.is_some() {
                map.insert("deprecated".to_string(), Value::Bool(true));
            }
        }
        schema
    }
}
