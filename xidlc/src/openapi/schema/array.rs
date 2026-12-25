use serde::Serialize;
use serde_json::Value;

use super::{Object, Schema, SchemaType, Type};
use crate::openapi::{Deprecated, RefOr, builder, extensions::Extensions, set_value, xml::Xml};

fn is_false(value: &bool) -> bool {
    !*value
}

/// Represents [`Array`] items in [JSON Schema Array][json_schema_array].
///
/// [json_schema_array]: <https://json-schema.org/understanding-json-schema/reference/array#items>
#[derive(Serialize, Clone, PartialEq)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(untagged)]
pub enum ArrayItems {
    /// Defines [`Array::items`] as [`RefOr::T(Schema)`]. This is the default for [`Array`].
    RefOrSchema(Box<RefOr<Schema>>),
    /// Defines [`Array::items`] as `false` indicating that no extra items are allowed to the
    /// [`Array`]. This can be used together with [`Array::prefix_items`] to disallow [additional
    /// items][additional_items] in [`Array`].
    ///
    /// [additional_items]: <https://json-schema.org/understanding-json-schema/reference/array#additionalitems>
    #[serde(with = "array_items_false")]
    False,
}

mod array_items_false {
    pub fn serialize<S: serde::Serializer>(serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(false)
    }

    // Only used when ArrayItems derives Deserialize under cfg(test).
    #[cfg(test)]
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
        use serde::de::Visitor;
        struct ItemsFalseVisitor;

        impl<'de> Visitor<'de> for ItemsFalseVisitor {
            type Value = ();
            fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                if !v {
                    Ok(())
                } else {
                    Err(serde::de::Error::custom(format!(
                        "invalid boolean value: {v}, expected false"
                    )))
                }
            }

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("expected boolean false")
            }
        }

        deserializer.deserialize_bool(ItemsFalseVisitor)
    }
}

impl Default for ArrayItems {
    fn default() -> Self {
        Self::RefOrSchema(Box::new(Object::with_type(SchemaType::AnyValue).into()))
    }
}

impl From<RefOr<Schema>> for ArrayItems {
    fn from(value: RefOr<Schema>) -> Self {
        Self::RefOrSchema(Box::new(value))
    }
}

builder! {
    ArrayBuilder;

    /// Array represents [`Vec`] or [`slice`] type of items.
    ///
    /// See [`Schema::Array`] for more details.
    #[non_exhaustive]
    #[derive(Serialize, Clone, PartialEq)]
    #[cfg_attr(test, derive(serde::Deserialize))]
    #[serde(rename_all = "camelCase")]
    pub struct Array {
        /// Type will always be [`SchemaType::Array`].
        #[serde(rename = "type")]
        pub schema_type: SchemaType,

        /// Changes the [`Array`] title.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub title: Option<String>,

        /// Items of the [`Array`].
        pub items: ArrayItems,

        /// Prefix items of [`Array`] is used to define item validation of tuples according [JSON schema
        /// item validation][item_validation].
        ///
        /// [item_validation]: <https://json-schema.org/understanding-json-schema/reference/array#tupleValidation>
        #[serde(skip_serializing_if = "Vec::is_empty", default)]
        pub prefix_items: Vec<Schema>,

        /// Description of the [`Array`]. Markdown syntax is supported.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub description: Option<String>,

        /// Marks the [`Array`] deprecated.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub deprecated: Option<Deprecated>,

        /// Example shown in UI of the value for richer documentation.
        ///
        /// **Deprecated since 3.0.x. Prefer [`Array::examples`] instead**
        #[serde(skip_serializing_if = "Option::is_none")]
        pub example: Option<Value>,

        /// Examples shown in UI of the value for richer documentation.
        #[serde(skip_serializing_if = "Vec::is_empty", default)]
        pub examples: Vec<Value>,

        /// Default value which is provided when user has not provided the input in Swagger UI.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub default: Option<Value>,

        /// Max length of the array.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub max_items: Option<usize>,

        /// Min length of the array.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub min_items: Option<usize>,

        /// Setting this to `true` will validate successfully if all elements of this [`Array`] are
        /// unique.
        #[serde(default, skip_serializing_if = "is_false")]
        pub unique_items: bool,

        /// Xml format of the array.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub xml: Option<Xml>,

        /// The `content_encoding` keyword specifies the encoding used to store the contents, as specified in
        /// [RFC 2054, part 6.1](https://tools.ietf.org/html/rfc2045) and [RFC 4648](RFC 2054, part 6.1).
        ///
        /// Typically this is either unset for _`string`_ content types which then uses the content
        /// encoding of the underlying JSON document. If the content is in _`binary`_ format such as an image or an audio
        /// set it to `base64` to encode it as _`Base64`_.
        ///
        /// See more details at <https://json-schema.org/understanding-json-schema/reference/non_json_data#contentencoding>
        #[serde(skip_serializing_if = "String::is_empty", default)]
        pub content_encoding: String,

        /// The _`content_media_type`_ keyword specifies the MIME type of the contents of a string,
        /// as described in [RFC 2046](https://tools.ietf.org/html/rfc2046).
        ///
        /// See more details at <https://json-schema.org/understanding-json-schema/reference/non_json_data#contentmediatype>
        #[serde(skip_serializing_if = "String::is_empty", default)]
        pub content_media_type: String,

        /// Optional extensions `x-something`.
        #[serde(skip_serializing_if = "Option::is_none", flatten)]
        pub extensions: Option<Extensions>,
    }
}

impl Default for Array {
    fn default() -> Self {
        Self {
            title: Default::default(),
            schema_type: Type::Array.into(),
            unique_items: bool::default(),
            items: Default::default(),
            prefix_items: Vec::default(),
            description: Default::default(),
            deprecated: Default::default(),
            example: Default::default(),
            examples: Default::default(),
            default: Default::default(),
            max_items: Default::default(),
            min_items: Default::default(),
            xml: Default::default(),
            extensions: Default::default(),
            content_encoding: Default::default(),
            content_media_type: Default::default(),
        }
    }
}

impl Array {
    /// Construct a new [`Array`] component from given [`Schema`].
    ///
    /// # Examples
    ///
    /// _**Create a `String` array component**_.
    /// ```rust
    /// # use xidlc::openapi::schema::{Schema, Array, Type, Object};
    /// let string_array = Array::new(Object::with_type(Type::String));
    /// ```
    pub fn new<I: Into<RefOr<Schema>>>(component: I) -> Self {
        Self {
            items: ArrayItems::RefOrSchema(Box::new(component.into())),
            ..Default::default()
        }
    }

    /// Construct a new nullable [`Array`] component from given [`Schema`].
    ///
    /// # Examples
    ///
    /// _**Create a nullable `String` array component**_.
    /// ```rust
    /// # use xidlc::openapi::schema::{Schema, Array, Type, Object};
    /// let string_array = Array::new_nullable(Object::with_type(Type::String));
    /// ```
    pub fn new_nullable<I: Into<RefOr<Schema>>>(component: I) -> Self {
        Self {
            items: ArrayItems::RefOrSchema(Box::new(component.into())),
            schema_type: SchemaType::from_iter([Type::Array, Type::Null]),
            ..Default::default()
        }
    }
}

impl ArrayBuilder {
    /// Set [`Schema`] type for the [`Array`].
    pub fn items<I: Into<ArrayItems>>(mut self, items: I) -> Self {
        set_value!(self items items.into())
    }

    /// Add prefix items of [`Array`] to define item validation of tuples according [JSON schema
    /// item validation][item_validation].
    ///
    /// [item_validation]: <https://json-schema.org/understanding-json-schema/reference/array#tupleValidation>
    pub fn prefix_items<I: IntoIterator<Item = S>, S: Into<Schema>>(mut self, items: I) -> Self {
        self.prefix_items = items
            .into_iter()
            .map(|item| item.into())
            .collect::<Vec<_>>();

        self
    }

    /// Change type of the array e.g. to change type to _`string`_
    /// use value `SchemaType::Type(Type::String)`.
    ///
    /// # Examples
    ///
    /// _**Make nullable string array.**_
    /// ```rust
    /// # use xidlc::openapi::schema::{ArrayBuilder, SchemaType, Type, Object};
    /// let _ = ArrayBuilder::new()
    ///     .schema_type(SchemaType::from_iter([Type::Array, Type::Null]))
    ///     .items(Object::with_type(Type::String))
    ///     .build();
    /// ```
    pub fn schema_type<T: Into<SchemaType>>(mut self, schema_type: T) -> Self {
        set_value!(self schema_type schema_type.into())
    }

    /// Add or change the title of the [`Array`].
    pub fn title<I: Into<String>>(mut self, title: Option<I>) -> Self {
        set_value!(self title title.map(|title| title.into()))
    }

    /// Add or change description of the property. Markdown syntax is supported.
    pub fn description<I: Into<String>>(mut self, description: Option<I>) -> Self {
        set_value!(self description description.map(|description| description.into()))
    }

    /// Add or change deprecated status for [`Array`].
    pub fn deprecated(mut self, deprecated: Option<Deprecated>) -> Self {
        set_value!(self deprecated deprecated)
    }

    /// Add or change example shown in UI of the value for richer documentation.
    ///
    /// **Deprecated since 3.0.x. Prefer [`Array::examples`] instead**
    #[deprecated = "Since OpenAPI 3.1 prefer using `examples`"]
    pub fn example(mut self, example: Option<Value>) -> Self {
        set_value!(self example example)
    }

    /// Add or change examples shown in UI of the value for richer documentation.
    pub fn examples<I: IntoIterator<Item = V>, V: Into<Value>>(mut self, examples: I) -> Self {
        set_value!(self examples examples.into_iter().map(Into::into).collect())
    }

    /// Add or change default value for the object which is provided when user has not provided the input in Swagger UI.
    pub fn default(mut self, default: Option<Value>) -> Self {
        set_value!(self default default)
    }

    /// Set maximum allowed length for [`Array`].
    pub fn max_items(mut self, max_items: Option<usize>) -> Self {
        set_value!(self max_items max_items)
    }

    /// Set minimum allowed length for [`Array`].
    pub fn min_items(mut self, min_items: Option<usize>) -> Self {
        set_value!(self min_items min_items)
    }

    /// Set or change whether [`Array`] should enforce all items to be unique.
    pub fn unique_items(mut self, unique_items: bool) -> Self {
        set_value!(self unique_items unique_items)
    }

    /// Set [`Xml`] formatting for [`Array`].
    pub fn xml(mut self, xml: Option<Xml>) -> Self {
        set_value!(self xml xml)
    }

    /// Set of change [`Object::content_encoding`]. Typically left empty but could be `base64` for
    /// example.
    pub fn content_encoding<S: Into<String>>(mut self, content_encoding: S) -> Self {
        set_value!(self content_encoding content_encoding.into())
    }

    /// Set of change [`Object::content_media_type`]. Value must be valid MIME type e.g.
    /// `application/json`.
    pub fn content_media_type<S: Into<String>>(mut self, content_media_type: S) -> Self {
        set_value!(self content_media_type content_media_type.into())
    }

    /// Add openapi extensions (`x-something`) for [`Array`].
    pub fn extensions(mut self, extensions: Option<Extensions>) -> Self {
        set_value!(self extensions extensions)
    }

    to_array_builder!();
}

component_from_builder!(ArrayBuilder);

impl From<Array> for Schema {
    fn from(array: Array) -> Self {
        Self::Array(array)
    }
}

impl From<Array> for RefOr<Schema> {
    fn from(array: Array) -> Self {
        Self::T(Schema::Array(array))
    }
}

impl From<ArrayBuilder> for ArrayItems {
    fn from(value: ArrayBuilder) -> Self {
        Self::RefOrSchema(Box::new(value.into()))
    }
}

impl From<ArrayBuilder> for RefOr<Schema> {
    fn from(array: ArrayBuilder) -> Self {
        Self::T(Schema::Array(array.build()))
    }
}

impl ToArray for Array {}

/// This convenience trait allows quick way to wrap any `RefOr<Schema>` with [`Array`] schema.
pub trait ToArray
where
    RefOr<Schema>: From<Self>,
    Self: Sized,
{
    /// Wrap this `RefOr<Schema>` with [`Array`].
    fn to_array(self) -> Array {
        Array::new(self)
    }
}
