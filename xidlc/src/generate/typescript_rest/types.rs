use crate::generate::typescript::definition::contexts::{TsType, ZodSchema};
use crate::generate::typescript::definition::names::ts_ident;
use crate::generate::typescript::definition::numeric_bounds::{ZodNumericBound, ZodNumericBounds};
use convert_case::{Case, Casing};
use serde::Serialize;
use xidl_parser::hir;

/// TypeScript REST naming helpers for cross-file model and schema references.
pub(crate) struct RestNames;

impl RestNames {
    /// Builds the TypeScript path segments for a scoped-name reference.
    pub(crate) fn scoped_name_parts(
        value: &hir::ScopedName,
        module_path: &[String],
    ) -> Vec<String> {
        let mut parts = value
            .name
            .iter()
            .map(|part| ts_ident(part))
            .collect::<Vec<_>>();
        if !value.is_root && parts.len() == 1 && !module_path.is_empty() {
            let mut qualified = module_path
                .iter()
                .map(|part| ts_ident(part))
                .collect::<Vec<_>>();
            qualified.append(&mut parts);
            parts = qualified;
        }
        parts
    }

    /// Renders a cross-file model type reference prefixed with `types.`.
    pub(crate) fn client_scoped_name(value: &hir::ScopedName, module_path: &[String]) -> String {
        let parts = Self::scoped_name_parts(value, module_path);
        if parts.is_empty() {
            "unknown".to_string()
        } else {
            format!("types.{}", parts.join("."))
        }
    }

    /// Renders a cross-file Zod schema reference prefixed with `prefix.`.
    pub(crate) fn prefixed_zod_ref(
        value: &hir::ScopedName,
        module_path: &[String],
        prefix: &str,
    ) -> String {
        let mut parts = Self::scoped_name_parts(value, module_path);
        if parts.is_empty() {
            return "unknownSchema".to_string();
        }
        if let Some(last) = parts.last_mut() {
            *last = format!("{last}Schema");
        }
        format!("{prefix}.{}", parts.join("."))
    }

    /// Formats a module-qualified TypeScript identifier path.
    pub(crate) fn scoped_name(module_path: &[String], ident: &str) -> String {
        if module_path.is_empty() {
            ts_ident(ident)
        } else {
            let mut parts = module_path
                .iter()
                .map(|part| ts_ident(part))
                .collect::<Vec<_>>();
            parts.push(ts_ident(ident));
            parts.join(".")
        }
    }

    /// Renders an IDL type with cross-file `types.*` model references.
    pub(crate) fn client_ts_type(ty: &hir::TypeSpec, module_path: &[String]) -> TsType {
        TsType::from_type_spec_with_scoped(ty, &|name| Self::client_scoped_name(name, module_path))
    }

    /// Builds the PascalCase prefix for generated REST request/response interfaces.
    pub(crate) fn method_struct_prefix(interface_name: &str, method_name: &str) -> String {
        format!(
            "{}{}",
            interface_name.to_case(Case::Pascal),
            method_name.to_case(Case::Pascal)
        )
    }
}

/// REST TypeScript type extending base model types with streaming and optional wrappers.
#[derive(Serialize, Clone)]
#[serde(untagged)]
pub(crate) enum RestTsType {
    Base(TsType),
    Ext(RestTsTypeExt),
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", content = "data")]
pub(crate) enum RestTsTypeExt {
    AsyncIterable(Box<RestTsType>),
    Optional(Box<RestTsType>),
}

impl RestTsType {
    /// Wraps a base TypeScript type.
    pub(crate) fn base(ty: TsType) -> Self {
        Self::Base(ty)
    }

    /// Projects an IDL type for REST client/server files referencing `types.*`.
    pub(crate) fn from_type_spec(ty: &hir::TypeSpec, module_path: &[String]) -> Self {
        Self::Base(RestNames::client_ts_type(ty, module_path))
    }

    /// Wraps a type in `AsyncIterable<T>`.
    pub(crate) fn async_iterable(inner: Self) -> Self {
        Self::Ext(RestTsTypeExt::AsyncIterable(Box::new(inner)))
    }

    /// Wraps a type in `T | undefined`.
    pub(crate) fn optional(inner: Self) -> Self {
        Self::Ext(RestTsTypeExt::Optional(Box::new(inner)))
    }
}

/// REST Zod schema extending base schemas with scalar text coercion and byte buffers.
#[derive(Serialize, Clone)]
#[serde(untagged)]
pub(crate) enum RestZodSchema {
    Base(ZodSchema),
    Ext(RestZodSchemaExt),
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", content = "data")]
pub(crate) enum RestZodSchemaExt {
    CoercedBoundedString {
        maximum: i64,
    },
    CoercedInteger {
        minimum: ZodNumericBound,
        maximum: ZodNumericBound,
        unsigned: bool,
    },
    CoercedBoolean,
    CoercedNumber {
        integer: bool,
        unsigned: bool,
        bounds: ZodNumericBounds,
    },
    ByteBuffer {
        maximum: Option<i64>,
    },
    RestArray {
        element: Box<RestZodSchema>,
        length: Option<i64>,
        maximum: Option<i64>,
    },
    RestRecord {
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<Box<RestZodSchema>>,
        value: Box<RestZodSchema>,
        maximum: Option<i64>,
    },
}

/// Module path and import prefix used when resolving cross-file REST Zod schemas.
#[derive(Clone, Copy)]
pub(crate) struct RestZodScope<'a> {
    module_path: &'a [String],
    prefix: &'a str,
}

impl<'a> RestZodScope<'a> {
    /// Creates a REST Zod resolution scope for `module_path` and model import `prefix`.
    pub(crate) fn new(module_path: &'a [String], prefix: &'a str) -> Self {
        Self {
            module_path,
            prefix,
        }
    }

    /// Builds a strict Zod schema referencing another generated model file via `prefix`.
    pub(crate) fn strict(
        self,
        ty: &hir::TypeSpec,
        constraints: Option<&hir::FieldConstraints>,
    ) -> RestZodSchema {
        RestZodSchema::Base(ZodSchema::from_type_spec_constrained(
            ty,
            constraints,
            &|name| RestNames::prefixed_zod_ref(name, self.module_path, self.prefix),
        ))
    }

    /// Builds a text-coercing Zod schema for scalar HTTP transport positions.
    pub(crate) fn coerced(
        self,
        ty: &hir::TypeSpec,
        constraints: Option<&hir::FieldConstraints>,
    ) -> RestZodSchema {
        match ty {
            hir::TypeSpec::IntegerType(value) => {
                let kind = hir::IntegerKind::from_hir(value);
                let (minimum, maximum) = ZodNumericBounds::for_integer(kind, constraints);
                RestZodSchema::Ext(RestZodSchemaExt::CoercedInteger {
                    minimum,
                    maximum,
                    unsigned: !kind.is_signed(),
                })
            }
            hir::TypeSpec::FloatingPtType => RestZodSchema::Ext(RestZodSchemaExt::CoercedNumber {
                integer: false,
                unsigned: false,
                bounds: ZodNumericBounds::for_float(constraints),
            }),
            hir::TypeSpec::Boolean => RestZodSchema::Ext(RestZodSchemaExt::CoercedBoolean),
            hir::TypeSpec::StringType(value) => RestZodSchema::coerced_string(value.bound.as_ref()),
            hir::TypeSpec::WideStringType(value) => {
                RestZodSchema::coerced_string(value.bound.as_ref())
            }
            hir::TypeSpec::FixedPtType(_) => {
                RestZodSchema::Base(ZodSchema::Primitive("coerce.number()".to_string()))
            }
            hir::TypeSpec::SequenceType(seq) => RestZodSchema::Ext(RestZodSchemaExt::RestArray {
                element: Box::new(self.coerced(&seq.ty, None)),
                length: None,
                maximum: seq
                    .len
                    .as_ref()
                    .and_then(|len| hir::const_expr_to_i64(&len.0)),
            }),
            hir::TypeSpec::MapType(map) => {
                let bounded_key = matches!(
                    map.key.as_ref(),
                    hir::TypeSpec::StringType(v) if v.bound.is_some()
                ) || matches!(
                    map.key.as_ref(),
                    hir::TypeSpec::WideStringType(v) if v.bound.is_some()
                );
                let key = bounded_key.then(|| Box::new(self.coerced(&map.key, None)));
                RestZodSchema::Ext(RestZodSchemaExt::RestRecord {
                    key,
                    value: Box::new(self.coerced(&map.value, None)),
                    maximum: map
                        .len
                        .as_ref()
                        .and_then(|bound| hir::const_expr_to_i64(&bound.0)),
                })
            }
            other => self.strict(other, constraints),
        }
    }
}

impl RestZodSchema {
    /// Builds a `Uint8Array` Zod schema with an optional byte length ceiling.
    pub(crate) fn byte_buffer(maximum: Option<i64>) -> Self {
        Self::Ext(RestZodSchemaExt::ByteBuffer { maximum })
    }

    /// Builds a `Uint8Array[]` Zod schema with optional item and list ceilings.
    pub(crate) fn byte_buffer_list(inner_maximum: Option<i64>, outer_maximum: Option<i64>) -> Self {
        Self::Ext(RestZodSchemaExt::RestArray {
            element: Box::new(Self::byte_buffer(inner_maximum)),
            length: None,
            maximum: outer_maximum,
        })
    }

    fn coerced_string(bound: Option<&hir::PositiveIntConst>) -> Self {
        match bound
            .and_then(|bound| hir::const_expr_to_i64(&bound.0))
            .filter(|bound| *bound > 0)
        {
            Some(maximum) => Self::Ext(RestZodSchemaExt::CoercedBoundedString { maximum }),
            None => Self::Base(ZodSchema::Primitive("coerce.string()".to_string())),
        }
    }
}

#[derive(Serialize, Clone)]
pub(crate) struct ParamDeclContext {
    pub(crate) prop: String,
    pub(crate) ty: TsType,
    pub(crate) schema: RestZodSchema,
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
    pub(crate) ty: RestTsType,
}
