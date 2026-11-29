use serde_json::{Value, json};
use xidl_parser::hir;

use crate::generate::utils::doc_lines_from_annotations;

#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) enum StreamKind {
    Server,
    Client,
    Bidi,
}

pub(super) fn doc_text(annotations: &[hir::Annotation]) -> Option<String> {
    let lines = doc_lines_from_annotations(annotations);
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

pub(super) fn stream_extension_direct(kind: StreamKind) -> Value {
    json!({
        "mode": stream_mode_name(kind),
        "codec": "json",
        "delivery": "direct",
    })
}

fn stream_mode_name(kind: StreamKind) -> &'static str {
    match kind {
        StreamKind::Server => "server",
        StreamKind::Client => "client",
        StreamKind::Bidi => "bidi",
    }
}
