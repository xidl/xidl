//! Apply evaluated field constraints without changing a shared component.

use crate::error::{IdlcError, IdlcResult};
use crate::openapi::schema::{AllOf, ObjectBuilder, Schema, SchemaType};
use crate::openapi::{Number, RefOr};
use xidl_parser::hir::FieldConstraints;

impl RefOr<Schema> {
    /// Keeps intrinsic integer bounds on sides the declaration does not constrain.
    pub(in crate::generate::openapi) fn constrained(
        self,
        field: Option<&FieldConstraints>,
    ) -> IdlcResult<Self> {
        let Some(field) = field else {
            return Ok(self);
        };
        let minimum = field.minimum.as_ref().map(Number::from_bound).transpose()?;
        let maximum = field.maximum.as_ref().map(Number::from_bound).transpose()?;
        match self {
            Self::T(Schema::Object(mut object)) => {
                object.minimum = minimum.or(object.minimum);
                object.maximum = maximum.or(object.maximum);
                object.default = field.default.clone().or(object.default);
                Ok(Self::T(Schema::Object(object)))
            }
            Self::Ref(_) => {
                // A typedef or enum keeps its original reference. Extra bounds
                // intersect it without imposing an object type on a scalar.
                let mut combined = AllOf::new();
                combined.items.push(self);
                if minimum.is_some() || maximum.is_some() {
                    let bounds = ObjectBuilder::new()
                        .schema_type(SchemaType::AnyValue)
                        .minimum(minimum)
                        .maximum(maximum);
                    combined.items.push(bounds.into());
                }
                combined.default = field.default.clone();
                Ok(Self::T(Schema::from(combined)))
            }
            _ => Err(IdlcError::fmt(
                "OpenAPI field constraints require a scalar schema",
            )),
        }
    }
}

impl Number {
    fn from_bound(value: &serde_json::Number) -> IdlcResult<Self> {
        if let Some(value) = value.as_i64() {
            Ok(value.into())
        } else if let Some(value) = value.as_u64() {
            Ok(value.into())
        } else if let Some(value) = value.as_f64() {
            Ok(value.into())
        } else {
            Err(IdlcError::fmt(format!(
                "invalid OpenAPI numeric bound {value}"
            )))
        }
    }
}
