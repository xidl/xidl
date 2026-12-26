//! Documentation, deprecation, reference, array, and scalar constraint helpers.

use serde_json::{Number, Value, json};
use xidl_parser::hir;

use crate::error::{IdlcError, IdlcResult};

use super::super::defs::DefsCollector;

/// Metadata helpers for documentation, deprecation, refs, arrays, and constraints.
pub(in crate::generate::mcp) struct SchemaMeta;

impl SchemaMeta {
    /// Renders a reference to a local named schema.
    pub(in crate::generate::mcp) fn local_ref(dotted_name: &str) -> Value {
        json!({ "$ref": format!("{}{dotted_name}", DefsCollector::LOCAL_DEF_PREFIX) })
    }

    /// Wraps `schema` with fixed-size array dimensions from `decl`, outermost first.
    pub(in crate::generate::mcp) fn apply_declarator(
        mut schema: Value,
        decl: &hir::Declarator,
    ) -> Value {
        if let hir::Declarator::ArrayDeclarator(array) = decl {
            for len in array.len.iter().rev() {
                schema = Self::fixed_array_schema(schema, len);
            }
        }
        schema
    }

    /// Reads compiler-collected doc comments attached to `annotations`.
    pub(in crate::generate::mcp) fn doc_text(annotations: &[hir::Annotation]) -> Option<String> {
        hir::Annotation::documentation(annotations)
    }

    /// Parses `@deprecated` metadata from `annotations`.
    pub(in crate::generate::mcp) fn deprecation(
        annotations: &[hir::Annotation],
    ) -> IdlcResult<Option<hir::DeprecatedInfo>> {
        hir::deprecated_info(annotations)
            .map_err(|reason| IdlcError::rpc(format!("MCP @deprecated: {reason}")))
    }

    /// Parses effective `@deprecated` metadata from innermost scope outward.
    pub(in crate::generate::mcp) fn effective_deprecation(
        levels: &[&[hir::Annotation]],
    ) -> IdlcResult<Option<hir::DeprecatedInfo>> {
        hir::effective_deprecated(levels)
            .map_err(|reason| IdlcError::rpc(format!("MCP @deprecated: {reason}")))
    }

    /// Appends a deprecation note to an existing doc description, if any.
    pub(in crate::generate::mcp) fn merge_deprecation_note(
        description: Option<String>,
        deprecated: Option<&hir::DeprecatedInfo>,
    ) -> Option<String> {
        match (description, deprecated) {
            (Some(text), Some(info)) => Some(format!("{text}\n\n{}", info.note())),
            (text, None) => text,
            (None, Some(info)) => Some(info.note()),
        }
    }

    /// Attaches `description` and Draft 2020-12 `deprecated` flags to `schema`.
    pub(in crate::generate::mcp) fn apply_doc_and_deprecation(
        schema: &mut Value,
        doc: Option<String>,
        deprecated: Option<&hir::DeprecatedInfo>,
    ) {
        let description = Self::merge_deprecation_note(doc, deprecated);
        let Value::Object(map) = schema else {
            return;
        };
        if let Some(text) = description.filter(|value| !value.is_empty())
            && !map.contains_key("description")
        {
            map.insert("description".to_string(), Value::String(text));
        }
        if deprecated.is_some() {
            map.insert("deprecated".to_string(), Value::Bool(true));
        }
    }

    /// Applies evaluated `FieldConstraints` (`@range`, `@min`, `@max`, `@default`).
    pub(in crate::generate::mcp) fn apply_constraints(
        schema: &mut Value,
        constraints: Option<&hir::FieldConstraints>,
    ) {
        let Some(constraints) = constraints else {
            return;
        };
        let Value::Object(map) = schema else {
            return;
        };
        if let Some(minimum) = &constraints.minimum {
            map.insert("minimum".to_string(), Value::Number(minimum.clone()));
        }
        if let Some(maximum) = &constraints.maximum {
            map.insert("maximum".to_string(), Value::Number(maximum.clone()));
        }
        if let Some(default) = &constraints.default {
            map.insert("default".to_string(), default.clone());
        }
    }

    /// Extracts literal scalar constraints from operation parameter annotations.
    pub(in crate::generate::mcp) fn constraints_from_annotations(
        annotations: &[hir::Annotation],
    ) -> Option<hir::FieldConstraints> {
        let mut constraints = hir::FieldConstraints::default();
        let mut any = false;
        for annotation in annotations {
            match annotation {
                hir::Annotation::Range { min, max } => {
                    if let Some(num) = Self::parse_number(min) {
                        constraints.minimum = Some(Self::tighter_min(constraints.minimum, num));
                        any = true;
                    }
                    if let Some(num) = Self::parse_number(max) {
                        constraints.maximum = Some(Self::tighter_max(constraints.maximum, num));
                        any = true;
                    }
                }
                hir::Annotation::Min { value } => {
                    if let Some(num) = Self::parse_number(value) {
                        constraints.minimum = Some(Self::tighter_min(constraints.minimum, num));
                        any = true;
                    }
                }
                hir::Annotation::Max { value } => {
                    if let Some(num) = Self::parse_number(value) {
                        constraints.maximum = Some(Self::tighter_max(constraints.maximum, num));
                        any = true;
                    }
                }
                hir::Annotation::Default { value } => {
                    if let Some(parsed) = Self::parse_default_value(value) {
                        constraints.default = Some(parsed);
                        any = true;
                    }
                }
                _ => {}
            }
        }
        any.then_some(constraints)
    }

    fn fixed_array_schema(items: Value, len: &hir::PositiveIntConst) -> Value {
        let mut out = json!({
            "type": "array",
            "items": items,
        });
        if let Some(size) = hir::const_expr_to_i64(&len.0)
            && size >= 0
        {
            let size = Value::Number((size as u64).into());
            out["minItems"] = size.clone();
            out["maxItems"] = size;
        }
        out
    }

    fn parse_number(raw: &str) -> Option<Number> {
        let trimmed = raw.trim();
        if let Ok(value) = trimmed.parse::<i64>() {
            return Some(value.into());
        }
        if let Ok(value) = trimmed.parse::<u64>() {
            return Some(value.into());
        }
        trimmed.parse::<f64>().ok().and_then(Number::from_f64)
    }

    fn parse_default_value(raw: &str) -> Option<Value> {
        let trimmed = raw.trim();
        if trimmed == "true" {
            return Some(Value::Bool(true));
        }
        if trimmed == "false" {
            return Some(Value::Bool(false));
        }
        if let Some(num) = Self::parse_number(trimmed) {
            return Some(Value::Number(num));
        }
        if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
            return serde_json::from_str::<String>(trimmed)
                .ok()
                .map(Value::String);
        }
        None
    }

    fn tighter_min(current: Option<Number>, candidate: Number) -> Number {
        match current {
            Some(existing) if existing.as_f64() > candidate.as_f64() => existing,
            _ => candidate,
        }
    }

    fn tighter_max(current: Option<Number>, candidate: Number) -> Number {
        match current {
            Some(existing) if existing.as_f64() < candidate.as_f64() => existing,
            _ => candidate,
        }
    }
}
