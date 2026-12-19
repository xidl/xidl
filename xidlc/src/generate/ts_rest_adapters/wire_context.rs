//! Data passed to the adapter's wire decoder template.

use crate::generate::typescript::definition::contexts::{TsType, ZodSchema};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct WireDefinition {
    pub name: String,
    pub output: TsType,
    pub body: WireBody,
}

impl WireDefinition {
    /// Reports whether this wire decoder calls `boundedString(...)`.
    pub(super) fn uses_bounded_string(&self) -> bool {
        match &self.body {
            WireBody::Value(schema) => schema.uses_bounded_string(),
            WireBody::Object(object) => object.uses_bounded_string(),
            WireBody::Union(objects) => objects.iter().any(WireObject::uses_bounded_string),
        }
    }
}

impl WireObject {
    fn uses_bounded_string(&self) -> bool {
        self.fields
            .iter()
            .any(|field| field.schema.uses_bounded_string())
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "data")]
pub(super) enum WireBody {
    Value(ZodSchema),
    Object(WireObject),
    Union(Vec<WireObject>),
}

#[derive(Serialize)]
pub(super) struct WireObject {
    pub keys: Vec<String>,
    pub forbidden: Vec<String>,
    pub catch_all: bool,
    pub fields: Vec<WireField>,
}

#[derive(Serialize)]
pub(super) struct WireField {
    pub prop: String,
    pub optional: bool,
    pub schema: ZodSchema,
    pub input: WireInput,
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "data")]
pub(super) enum WireInput {
    Named(String),
    Flatten {
        keys: Vec<String>,
        receives_rest: bool,
    },
}
