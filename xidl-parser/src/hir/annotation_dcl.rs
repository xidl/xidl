use super::*;
use serde::{Deserialize, Serialize};

/// Lowered OMG IDL4 `@annotation` declaration.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AnnotationDcl {
    /// Optional `local` / interface kind modifier carried by the declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AnnotationDclKind>,
    /// Annotation identifier.
    pub ident: String,
    /// Declared annotation members and nested helper declarations.
    pub body: Vec<AnnotationBody>,
}

/// Explicit marker for an `@annotation` declaration carrying an interface kind.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub enum AnnotationDclKind {
    /// The source declaration carried an interface kind clause.
    Declared,
}

/// Lowered body entry inside an [`AnnotationDcl`].
#[derive(Debug, Serialize, Deserialize, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum AnnotationBody {
    /// A parameter member of the annotation.
    AnnotationMember(AnnotationMember),
    /// A nested enum declaration.
    EnumDcl(EnumDcl),
    /// A nested constant declaration.
    ConstDcl(ConstDcl),
    /// A nested typedef declaration.
    TypedefDcl(TypedefDcl),
}

/// Lowered parameter member of an [`AnnotationDcl`].
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AnnotationMember {
    /// Declared parameter type.
    pub ty: AnnotationMemberType,
    /// Parameter name.
    pub ident: String,
    /// Optional default value expression.
    pub default: Option<ConstExpr>,
}

/// Lowered type of an [`AnnotationMember`].
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum AnnotationMemberType {
    /// Constant-compatible type.
    ConstType(ConstType),
    /// Dynamic `any` type.
    Any,
    /// Scoped type name.
    ScopedName(ScopedName),
}

impl From<crate::typed_ast::AnnotationDcl> for AnnotationDcl {
    fn from(value: crate::typed_ast::AnnotationDcl) -> Self {
        Self {
            kind: value.kind.map(|_| AnnotationDclKind::Declared),
            ident: value.ident.0,
            body: value.body.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<crate::typed_ast::AnnotationBody> for AnnotationBody {
    fn from(value: crate::typed_ast::AnnotationBody) -> Self {
        match value {
            crate::typed_ast::AnnotationBody::AnnotationMember(member) => {
                Self::AnnotationMember(member.into())
            }
            crate::typed_ast::AnnotationBody::EnumDcl(enum_dcl) => Self::EnumDcl(enum_dcl.into()),
            crate::typed_ast::AnnotationBody::ConstDcl(const_dcl) => {
                Self::ConstDcl(const_dcl.into())
            }
            crate::typed_ast::AnnotationBody::TypedefDcl(typedef_dcl) => {
                Self::TypedefDcl(typedef_dcl.into())
            }
        }
    }
}

impl From<crate::typed_ast::AnnotationMember> for AnnotationMember {
    fn from(value: crate::typed_ast::AnnotationMember) -> Self {
        Self {
            ty: value.ty.into(),
            ident: value.declarator.0.0,
            default: value.default.map(Into::into),
        }
    }
}

impl From<crate::typed_ast::AnnotationMemberType> for AnnotationMemberType {
    fn from(value: crate::typed_ast::AnnotationMemberType) -> Self {
        match value {
            crate::typed_ast::AnnotationMemberType::ConstType(ty) => Self::ConstType(ty.into()),
            crate::typed_ast::AnnotationMemberType::AnyConstType(_) => Self::Any,
            crate::typed_ast::AnnotationMemberType::ScopedName(name) => {
                Self::ScopedName(name.into())
            }
        }
    }
}
