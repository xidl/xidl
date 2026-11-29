use super::construction::Construction;
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct WireField {
    pub name: String,
    pub wire: String,
    pub ty: String,
    pub optional: bool,
    pub schema: WireValue,
    pub flatten: Option<Flatten>,
}

#[derive(Serialize)]
pub(super) struct Flatten {
    pub keys: Vec<String>,
    pub receives_rest: bool,
}

#[derive(Serialize)]
pub(super) struct WireDefinition {
    pub name: String,
    pub ty: String,
    pub fields: Vec<WireField>,
    pub kind: &'static str,
    pub inner: Option<WireValue>,
    pub keys: Vec<String>,
    pub forbidden: Vec<String>,
    pub catch_all: bool,
    pub construction: Option<Construction>,
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "data")]
pub(super) enum WireValue {
    Scalar(String),
    Named(String),
    Sequence {
        inner: Box<Self>,
        ty: String,
    },
    Map {
        ty: String,
        key: String,
        value: Box<Self>,
    },
    Boxed(Box<Self>),
    Optional(Box<Self>),
    Array {
        inner: Box<Self>,
        length: String,
    },
}
