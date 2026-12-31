use crate::generate::utils::declarator_name;
use xidl_parser::hir;

use super::contexts::{FieldTypeContext, FieldZodContext, TsType, ZodSchema};
use super::names::{ts_ident, ts_prop_name, ts_scoped_name, zod_schema_ref};
use super::numeric_bounds::ZodNumericBounds;

pub(crate) fn ts_type_for_decl(ty: &hir::TypeSpec, decl: &hir::Declarator) -> TsType {
    apply_array_ts(ts_type_for_type_spec(ty), decl)
}

pub(crate) fn ts_type_for_element(ty: &hir::ElementSpecTy, decl: &hir::Declarator) -> TsType {
    let base = match ty {
        hir::ElementSpecTy::TypeSpec(spec) => ts_type_for_type_spec(spec),
        hir::ElementSpecTy::ConstrTypeDcl(constr) => ts_type_for_constr_inline(constr),
    };
    apply_array_ts(base, decl)
}

pub(crate) fn ts_type_for_constr_inline(constr: &hir::ConstrTypeDcl) -> TsType {
    match constr {
        hir::ConstrTypeDcl::StructDcl(def) => {
            let mut fields = Vec::new();
            for member in def.members() {
                let optional = member.is_optional();
                for decl in &member.ident {
                    let name = hir::effective_wire_name(
                        declarator_name(decl),
                        &member.annotations,
                        &def.annotations,
                    );
                    let ty = ts_type_for_decl(&member.ty, decl);
                    fields.push(FieldTypeContext {
                        prop: ts_prop_name(&name),
                        ty,
                        optional,
                        doc: Vec::new(),
                    });
                }
            }
            TsType::InlineStruct(fields)
        }
        hir::ConstrTypeDcl::EnumDcl(def) => TsType::InlineEnum(
            def.member
                .iter()
                .map(|value| {
                    hir::effective_wire_name(&value.ident, &value.annotations, &def.annotations)
                })
                .collect(),
        ),
        hir::ConstrTypeDcl::UnionDef(def) => inline_union_ts(def),
        hir::ConstrTypeDcl::BitsetDcl(_) | hir::ConstrTypeDcl::BitmaskDcl(_) => {
            TsType::Primitive("number".into())
        }
        hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
            TsType::Any
        }
    }
}

fn inline_union_ts(def: &hir::UnionDef) -> TsType {
    let variants = super::union::TsUnion { definition: def }.types();
    if variants.is_empty() {
        TsType::Void
    } else if variants.len() == 1 {
        variants[0].clone()
    } else {
        TsType::Union(variants)
    }
}

pub(crate) fn zod_schema_for_constr_inline(constr: &hir::ConstrTypeDcl) -> ZodSchema {
    match constr {
        hir::ConstrTypeDcl::StructDcl(def) => {
            let mut fields = Vec::new();
            for member in def.members() {
                let optional = member.is_optional();
                for decl in &member.ident {
                    let name = hir::effective_wire_name(
                        declarator_name(decl),
                        &member.annotations,
                        &def.annotations,
                    );
                    let schema =
                        ZodSchema::for_decl(&member.ty, decl, member.constraints.as_deref());
                    fields.push(FieldZodContext {
                        prop: ts_prop_name(&name),
                        schema,
                        optional,
                        xjson_meta: None,
                    });
                }
            }
            ZodSchema::Object(fields)
        }
        hir::ConstrTypeDcl::EnumDcl(def) => inline_enum_zod(def),
        hir::ConstrTypeDcl::UnionDef(def) => inline_union_zod(def),
        hir::ConstrTypeDcl::BitsetDcl(_) | hir::ConstrTypeDcl::BitmaskDcl(_) => {
            ZodSchema::Primitive("number().int()".into())
        }
        hir::ConstrTypeDcl::StructForwardDcl(_) | hir::ConstrTypeDcl::UnionForwardDcl(_) => {
            ZodSchema::Any
        }
    }
}

fn inline_enum_zod(def: &hir::EnumDcl) -> ZodSchema {
    let values = def
        .member
        .iter()
        .map(|value| hir::effective_wire_name(&value.ident, &value.annotations, &def.annotations))
        .collect::<Vec<_>>();
    if values.is_empty() {
        ZodSchema::Never
    } else {
        ZodSchema::Enum(values)
    }
}

fn inline_union_zod(def: &hir::UnionDef) -> ZodSchema {
    super::union::TsUnion { definition: def }.schema()
}

pub(crate) fn ts_type_for_type_spec(ty: &hir::TypeSpec) -> TsType {
    TsType::from_type_spec_with_scoped(ty, &ts_scoped_name)
}

impl TsType {
    /// Maps an IDL type to a TypeScript type using `resolve_scoped` for named types.
    pub(crate) fn from_type_spec_with_scoped(
        ty: &hir::TypeSpec,
        resolve_scoped: &dyn Fn(&hir::ScopedName) -> String,
    ) -> Self {
        match ty {
            hir::TypeSpec::IntegerType(_) | hir::TypeSpec::FixedPtType(_) => {
                Self::Primitive("number".to_string())
            }
            hir::TypeSpec::FloatingPtType => Self::Primitive("number".to_string()),
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => {
                Self::Primitive("string".to_string())
            }
            hir::TypeSpec::Boolean => Self::Primitive("boolean".to_string()),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                Self::Any
            }
            hir::TypeSpec::ScopedName(value) => Self::ScopedName(resolve_scoped(value)),
            hir::TypeSpec::SequenceType(seq) => Self::Sequence(Box::new(
                Self::from_type_spec_with_scoped(&seq.ty, resolve_scoped),
            )),
            hir::TypeSpec::StringType(_) | hir::TypeSpec::WideStringType(_) => {
                Self::Primitive("string".to_string())
            }
            hir::TypeSpec::MapType(map) => Self::Map(Box::new(Self::from_type_spec_with_scoped(
                &map.value,
                resolve_scoped,
            ))),
            hir::TypeSpec::TemplateType(value) => ts_template_type(value, resolve_scoped),
        }
    }
}

impl ZodSchema {
    /// Builds a strict Zod schema for a field or typedef declarator.
    pub(crate) fn for_decl(
        ty: &hir::TypeSpec,
        decl: &hir::Declarator,
        constraints: Option<&hir::FieldConstraints>,
    ) -> Self {
        let scalar_constraints =
            constraints.filter(|_| matches!(decl, hir::Declarator::SimpleDeclarator(_)));
        apply_array_zod(
            Self::from_type_spec_constrained(ty, scalar_constraints, &zod_schema_ref),
            decl,
        )
    }

    /// Builds a strict Zod schema for a union arm element.
    pub(crate) fn for_element(
        ty: &hir::ElementSpecTy,
        decl: &hir::Declarator,
        constraints: Option<&hir::FieldConstraints>,
    ) -> Self {
        let scalar_constraints =
            constraints.filter(|_| matches!(decl, hir::Declarator::SimpleDeclarator(_)));
        let base = match ty {
            hir::ElementSpecTy::TypeSpec(spec) => {
                Self::from_type_spec_constrained(spec, scalar_constraints, &zod_schema_ref)
            }
            hir::ElementSpecTy::ConstrTypeDcl(constr) => zod_schema_for_constr_inline(constr),
        };
        apply_array_zod(base, decl)
    }

    /// Builds a strict Zod schema using `resolve_scoped` for named type references.
    ///
    /// JSON positions reject values whose JSON type differs from the declared
    /// member type, matching the Rust target's strict serde decoding.
    pub(crate) fn from_type_spec_constrained(
        ty: &hir::TypeSpec,
        constraints: Option<&hir::FieldConstraints>,
        resolve_scoped: &dyn Fn(&hir::ScopedName) -> String,
    ) -> Self {
        match ty {
            hir::TypeSpec::IntegerType(value) => {
                let kind = hir::IntegerKind::from_hir(value);
                let (minimum, maximum) = ZodNumericBounds::for_integer(kind, constraints);
                Self::Integer { minimum, maximum }
            }
            hir::TypeSpec::FloatingPtType => Self::Number(ZodNumericBounds::for_float(constraints)),
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => Self::Character,
            hir::TypeSpec::Boolean => Self::Primitive("boolean()".to_string()),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                Self::Any
            }
            hir::TypeSpec::ScopedName(value) => {
                let schema = Self::ScopedName(resolve_scoped(value));
                let bounds = ZodNumericBounds::from_constraints(constraints);
                if bounds.is_empty() {
                    schema
                } else {
                    Self::Bounded {
                        schema: Box::new(schema),
                        bounds,
                    }
                }
            }
            hir::TypeSpec::SequenceType(seq) => Self::Array {
                element: Box::new(Self::from_type_spec_constrained(
                    &seq.ty,
                    None,
                    resolve_scoped,
                )),
                length: None,
                maximum: seq
                    .len
                    .as_ref()
                    .and_then(|len| xidl_parser::hir::const_expr_to_i64(&len.0)),
            },
            hir::TypeSpec::StringType(value) => Self::string(value.bound.as_ref()),
            hir::TypeSpec::WideStringType(value) => Self::string(value.bound.as_ref()),
            hir::TypeSpec::FixedPtType(_) => Self::Primitive("number()".to_string()),
            hir::TypeSpec::MapType(map) => {
                let bounded_key = matches!(
                    map.key.as_ref(),
                    hir::TypeSpec::StringType(v) if v.bound.is_some()
                ) || matches!(
                    map.key.as_ref(),
                    hir::TypeSpec::WideStringType(v) if v.bound.is_some()
                );
                let key = bounded_key.then(|| {
                    Box::new(Self::from_type_spec_constrained(
                        &map.key,
                        None,
                        resolve_scoped,
                    ))
                });
                Self::Record {
                    key,
                    value: Box::new(Self::from_type_spec_constrained(
                        &map.value,
                        None,
                        resolve_scoped,
                    )),
                    maximum: map
                        .len
                        .as_ref()
                        .and_then(|bound| hir::const_expr_to_i64(&bound.0)),
                }
            }
            hir::TypeSpec::TemplateType(value) => {
                let ty = ts_template_type(value, &ts_scoped_name);
                Self::Custom(ty)
            }
        }
    }
}

fn ts_template_type(
    value: &hir::TemplateType,
    resolve_scoped: &dyn Fn(&hir::ScopedName) -> String,
) -> TsType {
    let args = value
        .args
        .iter()
        .map(|arg| TsType::from_type_spec_with_scoped(arg, resolve_scoped))
        .collect::<Vec<_>>();
    TsType::Template {
        ident: ts_ident(&value.ident),
        args,
    }
}

pub(crate) fn apply_array_ts(mut base: TsType, decl: &hir::Declarator) -> TsType {
    if let hir::Declarator::ArrayDeclarator(array) = decl {
        for _ in &array.len {
            base = TsType::Sequence(Box::new(base));
        }
    }
    base
}

pub(crate) fn apply_array_zod(mut base: ZodSchema, decl: &hir::Declarator) -> ZodSchema {
    if let hir::Declarator::ArrayDeclarator(array) = decl {
        for len in array.len.iter().rev() {
            base = ZodSchema::Array {
                element: Box::new(base),
                length: xidl_parser::hir::const_expr_to_i64(&len.0),
                maximum: None,
            };
        }
    }
    base
}
