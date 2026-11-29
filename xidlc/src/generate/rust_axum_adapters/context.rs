//! Serializable Rust rendering contexts; no cross-version inference lives here.

use super::construction::Construction;
use crate::generate::adapter::{ConversionTree, Needs, ValueTree};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Serialize, Default)]
pub(super) struct FileContext {
    pub versions: Vec<Version>,
    pub has_updates: bool,
    pub hooks: Vec<Hook>,
    pub readers: Vec<Reader>,
    pub needs: Vec<Needs>,
    pub update_stored: Vec<StoredBag>,
    pub decisions: Vec<Decision>,
    pub requests: Vec<Decision>,
    pub conversions: Vec<Conversion>,
    pub operations: Vec<Operation>,
    pub endpoints: Vec<Endpoint>,
    pub dispatches: Vec<Dispatch>,
    pub wire: Vec<WireDefinition>,
    pub types: Vec<TypeEndpoint>,
    pub helpers: BTreeSet<&'static str>,
}

#[derive(Serialize)]
pub(super) struct Version {
    pub id: String,
    pub module: String,
    pub raw_id: String,
    pub value: String,
}

/// A downcast hook reads stored values when its step removed members; an
/// update upcast hook also merges against the Head resource it receives.
#[derive(Serialize)]
pub(super) struct Hook {
    pub name: String,
    pub source: String,
    pub target: String,
    pub stored: bool,
    pub current: Option<String>,
}

/// One hook decision field, and whether the model side wraps it in `Some`.
#[derive(Serialize)]
pub(super) struct Assignment {
    pub name: String,
    pub wrap: bool,
}

/// Members one update operation's handler persists, named by its request chain.
#[derive(Serialize)]
pub(super) struct StoredBag {
    pub name: String,
    pub fields: Vec<Field>,
}

/// One stored-value accessor per removed member, keyed by the Head-side
/// instance that owns it; the application resolves identity itself.
#[derive(Serialize)]
pub(super) struct Reader {
    pub name: String,
    pub source: String,
    pub output: String,
    pub wire: String,
    pub version: String,
}

#[derive(Serialize)]
pub(super) struct Field {
    pub name: String,
    pub ty: String,
}

#[derive(Serialize)]
pub(super) struct Decision {
    pub name: String,
    pub fields: Vec<Field>,
}

#[derive(Serialize)]
pub(super) struct Conversion {
    pub name: String,
    pub source: String,
    pub target: String,
    pub kind: &'static str,
    pub hook: Option<String>,
    /// The hook reads stored values of this step.
    pub hook_stored: bool,
    /// The function threads stored values to its hook or to a callee.
    pub stored: bool,
    /// The function receives the Head resource of its update operation.
    pub current: bool,
    pub current_type: Option<String>,
    /// The hook merges against the Head resource.
    pub hook_current: bool,
    /// The function returns `Upcast<T, S>` and accumulates the bag.
    pub pair: bool,
    pub stored_type: Option<String>,
    /// The hook decision carries the operation's stored bag.
    pub stored_field: bool,
    pub copies: Vec<Copy>,
    pub assignments: Vec<Assignment>,
    pub absences: Vec<String>,
    pub construction: Option<Construction>,
    pub variants: Vec<String>,
    pub changed: Vec<ChangedVariant>,
    pub changed_type: String,
    pub value: Option<Value>,
    pub source_shape: Shape,
    pub target_shape: Shape,
    pub version: String,
    pub upward: bool,
    pub type_path: String,
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(super) enum Shape {
    Struct,
    Direct,
    Unit,
}

#[derive(Serialize)]
pub(super) struct Copy {
    pub source: String,
    pub access: String,
    pub target: String,
    pub value: Value,
}

#[derive(Serialize, Clone)]
pub(super) struct Call {
    pub name: String,
    pub stored: bool,
    pub current: bool,
    pub pair: bool,
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "data")]
pub(super) enum Value {
    Identity,
    Named(Call),
    Sequence(Box<Self>),
    Map {
        key: Box<Self>,
        value: Box<Self>,
    },
    Optional(Box<Self>),
    Array(Box<Self>),
    Boxed {
        source: bool,
        target: bool,
        value: Box<Self>,
    },
}

impl Value {
    pub(super) fn helpers(&self, used: &mut BTreeSet<&'static str>) {
        match self {
            Self::Sequence(value) => {
                used.insert("sequence");
                used.insert("locate");
                value.helpers(used);
            }
            Self::Array(value) => {
                used.insert("array");
                used.insert("locate");
                value.helpers(used);
            }
            Self::Map { key, value } => {
                used.insert("record");
                used.insert("locate");
                key.helpers(used);
                value.helpers(used);
            }
            Self::Optional(value) | Self::Boxed { value, .. } => value.helpers(used),
            Self::Identity | Self::Named(_) => {}
        }
    }
}

impl ValueTree for Value {
    fn call_name(&self) -> Option<&str> {
        match self {
            Self::Named(call) => Some(&call.name),
            _ => None,
        }
    }

    fn set_call_stored(&mut self, stored: bool) {
        if let Self::Named(call) = self {
            call.stored = stored;
        }
    }

    fn set_call_marks(&mut self, current: bool, pair: bool) {
        if let Self::Named(call) = self {
            call.current = current;
            call.pair = pair;
        }
    }

    fn children(&self) -> Vec<&Self> {
        match self {
            Self::Sequence(value)
            | Self::Array(value)
            | Self::Optional(value)
            | Self::Boxed { value, .. } => vec![value],
            Self::Map { key, value } => vec![key, value],
            Self::Identity | Self::Named(_) => Vec::new(),
        }
    }

    fn children_mut(&mut self) -> Vec<&mut Self> {
        match self {
            Self::Sequence(value)
            | Self::Array(value)
            | Self::Optional(value)
            | Self::Boxed { value, .. } => vec![value],
            Self::Map { key, value } => vec![key, value],
            Self::Identity | Self::Named(_) => Vec::new(),
        }
    }
}

impl ConversionTree for Conversion {
    type Value = Value;

    fn name(&self) -> &str {
        &self.name
    }

    fn is_stored(&self) -> bool {
        self.stored
    }

    fn set_stored(&mut self, stored: bool) {
        self.stored = stored;
    }

    fn values(&self) -> Vec<&Self::Value> {
        let mut values = self
            .copies
            .iter()
            .map(|copy| &copy.value)
            .collect::<Vec<_>>();
        values.extend(self.value.iter());
        values
    }

    fn values_mut(&mut self) -> Vec<&mut Self::Value> {
        let mut values = self
            .copies
            .iter_mut()
            .map(|copy| &mut copy.value)
            .collect::<Vec<_>>();
        values.extend(self.value.iter_mut());
        values
    }

    fn mark_values_mut(&mut self) -> Vec<&mut Self::Value> {
        self.values_mut()
    }

    fn marks(&self) -> (bool, bool) {
        (self.current, self.pair)
    }
}

#[derive(Serialize)]
pub(super) struct ChangedVariant {
    pub name: String,
    pub ty: Option<String>,
}

#[derive(Serialize)]
pub(super) struct ErrorArm {
    pub source: String,
    pub target: Option<String>,
    pub call: Option<Call>,
    pub hook: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Operation {
    pub current: bool,
    pub prefix: String,
    pub source_error: String,
    pub target_error: String,
    pub arms: Vec<ErrorArm>,
    pub source_typed_error: bool,
    pub target_typed_error: bool,
    pub stored: bool,
}

#[derive(Serialize)]
pub(super) struct TypeEndpoint {
    pub name: String,
    pub function: String,
    pub head: String,
    pub variants: Vec<TypeVariant>,
    pub exhaustive: bool,
    pub stored: bool,
}

#[derive(Serialize)]
pub(super) struct TypeVariant {
    pub id: String,
    pub ty: String,
    pub calls: Vec<Call>,
}

#[derive(Serialize)]
pub(super) struct Endpoint {
    pub current: bool,
    pub current_type: Option<String>,
    pub prefix: String,
    pub version_id: String,
    pub request: String,
    pub head_request: String,
    pub response: String,
    pub head_response: String,
    pub error: String,
    pub head_error: String,
    pub result: String,
    pub head_result: String,
    pub upcast: Vec<Call>,
    pub downcast: Vec<Call>,
    pub downcast_error: Vec<Call>,
    pub parameters: Vec<WireField>,
    pub stored: bool,
    pub stored_type: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Dispatch {
    pub prefix: String,
    pub outcome: String,
    pub request: String,
    pub response: String,
    pub error: String,
    pub head_result: String,
    pub variants: Vec<DispatchVariant>,
    pub exhaustive: bool,
    pub stored: bool,
    pub stored_type: Option<String>,
    pub current: bool,
    pub current_type: Option<String>,
}

#[derive(Serialize)]
pub(super) struct DispatchVariant {
    pub id: String,
    pub prefix: String,
    pub result: String,
    pub stored: bool,
    pub current: bool,
}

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
