use std::collections::HashSet;

use crate::error::{ParseError, ParserResult};
use crate::hir::{self, ParamAttribute, StreamKind};
pub(super) use crate::hir::{has_annotation, has_optional_annotation};

use super::JsonRpcMethodKind;

#[cfg(test)]
mod tests;

pub(super) fn param_is_input(attr: Option<&hir::ParamAttribute>) -> bool {
    ParamAttribute::direction(attr).is_input()
}

pub(super) fn param_is_output(attr: Option<&hir::ParamAttribute>) -> bool {
    ParamAttribute::direction(attr).is_output()
}

pub(super) fn stream_kind(
    annotations: &[hir::Annotation],
) -> ParserResult<Option<JsonRpcMethodKind>> {
    let kind = StreamKind::from_annotations(annotations)
        .map_err(|err| ParseError::Message(err.to_string()))?;
    Ok(kind.map(|value| match value {
        StreamKind::Server => JsonRpcMethodKind::ServerStream,
        StreamKind::Client => JsonRpcMethodKind::ClientStream,
        StreamKind::Bidi => JsonRpcMethodKind::BidiStream,
    }))
}

pub(super) fn validate_attr_collision(
    user_ops: &HashSet<&str>,
    attr_name: &str,
    candidates: &[&str],
) -> ParserResult<()> {
    let conflicts = candidates
        .iter()
        .copied()
        .filter(|name| !name.is_empty() && user_ops.contains(*name))
        .collect::<Vec<_>>();
    if !conflicts.is_empty() {
        let conflict = conflicts
            .iter()
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(" or ");
        return Err(ParseError::Message(format!(
            "attribute `{attr_name}` conflicts with user-defined operation `{conflict}`"
        )));
    }
    Ok(())
}
