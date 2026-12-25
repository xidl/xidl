//! Implements [OpenAPI Schema Object][schema] types which can be
//! used to define field properties, enum values, array or object types.
//!
//! [schema]: https://spec.openapis.org/oas/latest.html#schema-object

macro_rules! component_from_builder {
    ( $name:ident ) => {
        impl From<$name> for super::Schema {
            fn from(builder: $name) -> Self {
                builder.build().into()
            }
        }
    };
}

macro_rules! to_array_builder {
    () => {
        /// Construct a new [`ArrayBuilder`](super::ArrayBuilder) with this component set to
        /// [`ArrayBuilder::items`](super::ArrayBuilder::items).
        pub fn to_array_builder(self) -> super::ArrayBuilder {
            super::ArrayBuilder::from(super::Array::new(self))
        }
    };
}

mod array;
mod components;
mod composition;
mod discriminator;
mod object;
#[cfg(test)]
mod tests;
mod types;

pub use self::{
    array::{Array, ArrayBuilder, ArrayItems, ToArray},
    components::{Components, ComponentsBuilder},
    composition::{AllOf, AllOfBuilder, AnyOf, AnyOfBuilder, OneOf, OneOfBuilder},
    discriminator::Discriminator,
    object::{AdditionalProperties, Object, ObjectBuilder},
    types::{KnownFormat, Ref, RefBuilder, SchemaFormat, SchemaType, Type},
};

use serde::Serialize;

use super::RefOr;

/// Create an _`empty`_ [`Schema`] that serializes to _`null`_.
///
/// Can be used in places where an item can be serialized as `null`. This is used with unit type
/// enum variants and tuple unit types.
pub fn empty() -> Schema {
    Schema::Object(
        ObjectBuilder::new()
            .schema_type(SchemaType::AnyValue)
            .default(Some(serde_json::Value::Null))
            .into(),
    )
}

/// Is super type for [OpenAPI Schema Object][schemas]. Schema is reusable resource what can be
/// referenced from path operations and other components using [`Ref`].
///
/// [schemas]: https://spec.openapis.org/oas/latest.html#schema-object
#[non_exhaustive]
#[derive(Serialize, Clone, PartialEq)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(untagged, rename_all = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum Schema {
    /// Defines array schema from another schema. Typically used with
    /// [`Schema::Object`]. Slice and Vec types are translated to [`Schema::Array`] types.
    Array(Array),
    /// Defines object schema. Object is either `object` holding **properties** which are other [`Schema`]s
    /// or can be a field within the [`Object`].
    Object(Object),
    /// Creates a _OneOf_ type [composite Object][composite] schema. This schema
    /// is used to map multiple schemas together where API endpoint could return any of them.
    /// [`Schema::OneOf`] is created form mixed enum where enum contains various variants.
    ///
    /// [composite]: https://spec.openapis.org/oas/latest.html#components-object
    OneOf(OneOf),

    /// Creates a _AllOf_ type [composite Object][composite] schema.
    ///
    /// [composite]: https://spec.openapis.org/oas/latest.html#components-object
    AllOf(AllOf),

    /// Creates a _AnyOf_ type [composite Object][composite] schema.
    ///
    /// [composite]: https://spec.openapis.org/oas/latest.html#components-object
    AnyOf(AnyOf),
}

impl Default for Schema {
    fn default() -> Self {
        Schema::Object(Object::default())
    }
}

impl From<RefOr<Schema>> for Schema {
    fn from(value: RefOr<Schema>) -> Self {
        match value {
            RefOr::Ref(_) => {
                panic!("Invalid type `RefOr::Ref` provided, cannot convert to RefOr::T<Schema>")
            }
            RefOr::T(value) => value,
        }
    }
}
