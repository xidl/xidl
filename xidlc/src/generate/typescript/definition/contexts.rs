use std::collections::HashSet;

use serde::Serialize;

use crate::generate::typescript::TypescriptRenderer;

/// Shared render state threaded through the TypeScript generator.
///
/// `recursive` holds the canonical HIR paths of every schema that
/// participates in a recursive cycle; generators must defer those schemas
/// (for example with `z.lazy`) so they are not evaluated before declaration.
#[derive(Clone, Copy)]
pub(crate) struct TsRenderCtx<'a> {
    pub(crate) renderer: &'a TypescriptRenderer,
    pub(crate) file_stem: &'a str,
    pub(crate) recursive: &'a HashSet<Vec<String>>,
}

#[derive(Serialize)]
pub(crate) struct TypesFileContext {
    pub(crate) blocks: Vec<String>,
    pub(crate) imports: Vec<String>,
    pub(crate) import_suffix: String,
    pub(crate) root_import: bool,
    pub(crate) file_stem: String,
    pub(crate) has_bounded_string: bool,
    pub(crate) has_internal_tag: bool,
}

#[derive(Serialize)]
pub(crate) struct ModuleContext {
    pub(crate) ident: String,
    pub(crate) doc: Vec<String>,
    pub(crate) blocks: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", content = "data")]
pub(crate) enum TsType {
    Primitive(String),
    ScopedName(String),
    Sequence(Box<TsType>),
    Map(Box<TsType>),
    Template {
        ident: String,
        args: Vec<TsType>,
    },
    InlineStruct(Vec<FieldTypeContext>),
    InlineEnum(Vec<String>),
    Tagged {
        member: String,
        case: Box<TaggedCase<TsType>>,
    },
    Union(Vec<TsType>),
    Any,
    Void,
    AsyncIterable(Box<TsType>),
    Optional(Box<TsType>),
}

/// Whether a schema position may coerce text into the declared type.
#[derive(Serialize, Clone)]
pub(crate) struct TaggedCase<T> {
    pub(crate) labels: Vec<String>,
    pub(crate) payload: T,
}

#[derive(Clone, Copy)]
pub(super) enum ZodCoercion {
    Strict,
    Coerce,
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", content = "data")]
pub(crate) enum ZodSchema {
    Primitive(String),
    /// A string constrained to at most `maximum` Unicode scalar values.
    BoundedString {
        maximum: i64,
        coerce: bool,
    },
    /// One Unicode scalar value, including a non-BMP code point.
    Character,
    /// IDL width limits, rendered as decimal literals without host precision loss.
    Integer {
        minimum: String,
        maximum: String,
        maximum_exclusive: bool,
        unsigned: bool,
        coerce: bool,
    },
    /// A complete schema expression rendered verbatim.
    Raw(String),
    /// Numeric scalar text validates a strict decimal grammar before coercing.
    CoercedNumber {
        integer: bool,
        unsigned: bool,
    },
    ScopedName(String),
    Array {
        element: Box<ZodSchema>,
        length: Option<i64>,
        maximum: Option<i64>,
    },
    #[cfg(any(
        feature = "gen-typescript-rest",
        feature = "gen-typescript-rest-adapters"
    ))]
    ByteBuffer {
        maximum: Option<i64>,
    },
    Record {
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<Box<ZodSchema>>,
        value: Box<ZodSchema>,
        maximum: Option<i64>,
    },
    Object {
        fields: Vec<FieldZodContext>,
        is_final: bool,
    },
    DiscriminatedUnion {
        member: String,
        cases: Vec<TaggedCase<ZodSchema>>,
    },
    Enum(Vec<String>),
    Union(Vec<ZodSchema>),
    Custom(TsType),
    Any,
    Never,
}

impl ZodSchema {
    /// Builds a string schema, honoring a positive code-point bound when present.
    pub(super) fn string(
        bound: Option<&xidl_parser::hir::PositiveIntConst>,
        coercion: ZodCoercion,
    ) -> Self {
        match bound
            .and_then(|bound| xidl_parser::hir::const_expr_to_i64(&bound.0))
            .filter(|bound| *bound > 0)
        {
            Some(maximum) => Self::BoundedString {
                maximum,
                coerce: matches!(coercion, ZodCoercion::Coerce),
            },
            None => Self::Primitive(
                match coercion {
                    ZodCoercion::Strict => "string()",
                    ZodCoercion::Coerce => "coerce.string()",
                }
                .to_string(),
            ),
        }
    }
}

#[cfg(feature = "gen-typescript-rest-adapters")]
impl ZodSchema {
    /// Reports whether rendering this schema calls `boundedString(...)`.
    pub(crate) fn uses_bounded_string(&self) -> bool {
        match self {
            Self::BoundedString { .. } => true,
            Self::Array { element, .. } => element.uses_bounded_string(),
            Self::Record { key, value, .. } => {
                key.as_deref().is_some_and(Self::uses_bounded_string) || value.uses_bounded_string()
            }
            Self::DiscriminatedUnion { cases, .. } => {
                cases.iter().any(|case| case.payload.uses_bounded_string())
            }
            Self::Object { fields, .. } => fields
                .iter()
                .any(|field| field.schema.uses_bounded_string()),
            Self::Union(variants) => variants.iter().any(Self::uses_bounded_string),
            Self::Primitive(_)
            | Self::Character
            | Self::Integer { .. }
            | Self::Raw(_)
            | Self::CoercedNumber { .. }
            | Self::ScopedName(_)
            | Self::ByteBuffer { .. }
            | Self::Enum(_)
            | Self::Custom(_)
            | Self::Any
            | Self::Never => false,
        }
    }
}

#[derive(Serialize, Clone)]
pub(crate) struct FieldTypeContext {
    pub(crate) prop: String,
    pub(crate) ty: TsType,
    pub(crate) optional: bool,
    pub(crate) doc: Vec<String>,
}

#[derive(Serialize, Clone)]
pub(crate) struct XjsonMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) flatten: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) omitempty: Option<bool>,
}

#[derive(Serialize, Clone)]
pub(crate) struct FieldZodContext {
    pub(crate) prop: String,
    pub(crate) schema: ZodSchema,
    pub(crate) optional: bool,
    pub(crate) xjson_meta: Option<XjsonMeta>,
}

#[derive(Serialize)]
pub(crate) struct StructTypeContext {
    pub(crate) ident: String,
    pub(crate) extends: Option<Vec<TsType>>,
    pub(crate) fields: Vec<FieldTypeContext>,
    pub(crate) doc: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct StructZodContext {
    pub(crate) is_final: bool,
    pub(crate) ident: String,
    pub(crate) schema_name: String,
    pub(crate) fields: Vec<FieldZodContext>,
    pub(crate) recursive: bool,
    pub(crate) type_path: String,
    pub(crate) file_stem: String,
}

#[derive(Serialize)]
pub(crate) struct EnumTypeContext {
    pub(crate) ident: String,
    pub(crate) members: Vec<String>,
    pub(crate) doc: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct EnumZodContext {
    pub(crate) ident: String,
    pub(crate) schema_name: String,
    pub(crate) values: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct UnionTypeContext {
    pub(crate) ident: String,
    pub(crate) variants: Vec<TsType>,
    pub(crate) doc: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct TypedefTypeContext {
    pub(crate) name: String,
    pub(crate) type_expr: TsType,
    pub(crate) doc: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct NamedSchemaContext {
    pub(crate) schema_name: String,
    pub(crate) schema_expr: ZodSchema,
    pub(crate) recursive: bool,
    pub(crate) type_path: String,
    pub(crate) file_stem: String,
}

#[derive(Serialize, Clone)]
pub(crate) struct ParamDeclContext {
    pub(crate) prop: String,
    pub(crate) ty: TsType,
    pub(crate) schema: ZodSchema,
    pub(crate) optional: bool,
    pub(crate) doc: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct RequestContext {
    pub(crate) name: String,
    pub(crate) params: Vec<ParamDeclContext>,
    pub(crate) doc: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct RequestZodContext {
    pub(crate) name: String,
    pub(crate) schema_name: String,
    pub(crate) params: Vec<ParamDeclContext>,
}

#[derive(Serialize, Clone)]
pub(crate) struct ClientParamContext {
    pub(crate) name: String,
    pub(crate) key_name: String,
    pub(crate) ty: TsType,
}
