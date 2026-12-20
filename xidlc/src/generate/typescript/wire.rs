//! TypeScript-specific representation checks on a projected, validated wire shape.

use super::TypescriptCodegen;
use crate::error::{IdlcError, IdlcResult};
use xidl_parser::semantic::wire_shape::{UnionLayout, WireShapes};

// Object.getOwnPropertyNames(Object.prototype).sort() in Node.js.
const PROTOTYPE_KEYS: &[&str] = &[
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "__proto__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

impl TypescriptCodegen {
    pub(in crate::generate) fn validate_tag(
        target: &str,
        path: &str,
        shapes: &WireShapes<'_>,
    ) -> IdlcResult<()> {
        let Some(union) = shapes.union(path) else {
            return Err(IdlcError::rpc(format!(
                "{target}: unresolved union '{path}'"
            )));
        };
        let UnionLayout::Internal { member } = union.wire_layout() else {
            return Ok(());
        };
        if PROTOTYPE_KEYS.contains(&member.as_str()) {
            return Err(IdlcError::rpc(format!(
                "{target}: union '{path}' @discriminator key '{member}' is inherited from JavaScript \
                 Object.prototype and cannot index Zod union cases"
            )));
        }
        for case in &union.case {
            let payload = shapes
                .payload(path, &case.element)
                .map_err(|error| IdlcError::rpc(format!("{target}: union '{path}': {error}")))?;
            if payload.non_wire_members.contains(&member) {
                let name = case.element.value.name();
                return Err(IdlcError::rpc(format!(
                    "{target}: union '{path}' case '{name}' has a TypeScript property '{member}' \
                     that collides with @discriminator"
                )));
            }
        }
        Ok(())
    }
}
