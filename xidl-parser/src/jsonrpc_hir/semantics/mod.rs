use std::collections::HashSet;

use crate::error::{ParseError, ParserResult};
use crate::hir::{self, annotation_name};
pub(super) use crate::hir::{has_annotation, has_optional_annotation};

use super::JsonRpcMethodKind;

#[cfg(test)]
mod tests;

pub(super) fn param_is_input(attr: Option<&hir::ParamAttribute>) -> bool {
    !matches!(attr.map(|value| value.0.as_str()), Some("out"))
}

pub(super) fn param_is_output(attr: Option<&hir::ParamAttribute>) -> bool {
    matches!(attr.map(|value| value.0.as_str()), Some("out" | "inout"))
}

pub(super) fn stream_kind(
    annotations: &[hir::Annotation],
) -> ParserResult<Option<JsonRpcMethodKind>> {
    let mut out = None;
    for annotation in annotations {
        let Some(name) = annotation_name(annotation) else {
            continue;
        };
        let current = if name.eq_ignore_ascii_case("server_stream") {
            Some(JsonRpcMethodKind::ServerStream)
        } else if name.eq_ignore_ascii_case("client_stream") {
            Some(JsonRpcMethodKind::ClientStream)
        } else if name.eq_ignore_ascii_case("bidi_stream") {
            Some(JsonRpcMethodKind::BidiStream)
        } else {
            None
        };
        let Some(current) = current else {
            continue;
        };
        match out {
            None => out = Some(current),
            Some(prev) if prev == current => {}
            Some(_) => {
                return Err(ParseError::Message(
                    "@server_stream/@client_stream/@bidi_stream are mutually exclusive".to_string(),
                ));
            }
        }
    }
    Ok(out)
}

pub(super) fn validate_attr_collision(
    user_ops: &HashSet<&str>,
    attr_name: &str,
    getter: &str,
    setter: &str,
) -> ParserResult<()> {
    let getter_conflict = user_ops.contains(getter);
    let setter_conflict = !setter.is_empty() && user_ops.contains(setter);
    if getter_conflict || setter_conflict {
        let conflict = if setter.is_empty() {
            format!("`{getter}`")
        } else {
            format!("`{getter}` or `{setter}`")
        };
        return Err(ParseError::Message(format!(
            "attribute `{attr_name}` conflicts with user-defined operation `{conflict}`"
        )));
    }
    Ok(())
}
