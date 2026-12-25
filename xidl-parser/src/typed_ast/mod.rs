mod doc_comments;
mod parse_context;
pub use parse_context::{FromTreeSitter, ParseContext};

mod base_types;
pub use base_types::*;
use serde::Serialize;

mod expr;
pub use expr::*;
use xidl_parser_derive::Parser;

mod annotation;
pub use annotation::*;

mod annotation_dcl;
pub use annotation_dcl::*;

mod annotation_builtin;
pub use annotation_builtin::*;

mod preproc;
pub use preproc::*;

mod import_dcl;
pub use import_dcl::*;

mod bitmask;
pub use bitmask::*;

mod interface;
pub use interface::*;

mod union;
pub use union::*;

mod typedef_dcl_imp;
pub use typedef_dcl_imp::*;

mod module_dcl;
pub use module_dcl::*;

mod exception_dcl;
pub use exception_dcl::*;

mod template_module;
pub use template_module::*;

#[derive(Clone, Debug, Parser, Serialize)]
pub struct Specification(pub Vec<Definition>);

#[derive(Clone, Debug, Parser, Serialize)]
pub enum Definition {
    ModuleDcl(ModuleDcl),
    TypeDcl(TypeDcl),
    ConstDcl(ConstDcl),
    ExceptDcl(ExceptDcl),
    InterfaceDcl(InterfaceDcl),
    AnnotationDcl(AnnotationDcl),
    TemplateModuleDcl(TemplateModuleDcl),
    TemplateModuleInst(TemplateModuleInst),
    ImportDcl(ImportDcl),
    PreprocInclude(PreprocInclude),
    PreprocCall(PreprocCall),
    PreprocDefine(PreprocDefine),
}

#[derive(Clone, Debug, Serialize)]
pub struct TypeDcl {
    pub annotations: Vec<AnnotationAppl>,
    pub decl: TypeDclInner,
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(transparent)]
#[allow(clippy::large_enum_variant)]
pub enum TypeDclInner {
    ConstrTypeDcl(ConstrTypeDcl),
    NativeDcl(NativeDcl),
    TypedefDcl(TypedefDcl),
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for TypeDcl {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("type_dcl"));
        let mut annotations = Vec::new();
        let mut decl = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("constr_type_dcl")
                | xidl_parser_derive::node_id!("native_dcl")
                | xidl_parser_derive::node_id!("typedef_dcl") => {
                    decl = Some(TypeDclInner::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        if let Some(doc) = ctx.take_doc_comment(&node) {
            annotations.insert(0, AnnotationAppl::doc(doc));
        }
        Ok(Self {
            annotations,
            decl: decl.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing type decl",
                    node.kind()
                ))
            })?,
        })
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct NativeDcl {
    pub decl: SimpleDeclarator,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum ConstrTypeDcl {
    StructDcl(StructDcl),
    UnionDcl(UnionDcl),
    EnumDcl(EnumDcl),
    BitsetDcl(BitsetDcl),
    BitmaskDcl(BitmaskDcl),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum StructDcl {
    StructForwardDcl(StructForwardDcl),
    StructDef(StructDef),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct StructForwardDcl {
    pub ident: Identifier,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct StructDef {
    pub ident: Identifier,
    pub parent: Vec<ScopedName>,
    pub member: Vec<Member>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Member {
    pub annotations: Vec<AnnotationAppl>,
    pub ty: TypeSpec,
    pub ident: Declarators,
    pub default: Option<Default>,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for Member {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("member"));
        let mut annotations = Vec::new();
        let mut ty = None;
        let mut ident = None;
        let mut default = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("type_spec") => {
                    ty = Some(TypeSpec::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("declarators") => {
                    ident = Some(Declarators::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("default") => {
                    default = Some(Default::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        if let Some(doc) = ctx.take_doc_comment(&node) {
            annotations.insert(0, AnnotationAppl::doc(doc));
        }
        Ok(Self {
            annotations,
            ty: ty.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing type",
                    node.kind()
                ))
            })?,
            ident: ident.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing declarators",
                    node.kind()
                ))
            })?,
            default,
        })
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct Default(pub ConstExpr);

#[derive(Clone, Debug, Serialize)]
pub struct ConstDcl {
    pub annotations: Vec<AnnotationAppl>,
    pub ty: ConstType,
    pub ident: Identifier,
    pub value: ConstExpr,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for ConstDcl {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("const_dcl"));
        let mut annotations = Vec::new();
        let mut ty = None;
        let mut ident = None;
        let mut value = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("const_type") => {
                    ty = Some(ConstType::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("identifier") => {
                    ident = Some(Identifier::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("const_expr") => {
                    value = Some(ConstExpr::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        if let Some(doc) = ctx.take_doc_comment(&node) {
            annotations.insert(0, AnnotationAppl::doc(doc));
        }
        Ok(Self {
            annotations,
            ty: ty.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing const type",
                    node.kind()
                ))
            })?,
            ident: ident.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing identifier",
                    node.kind()
                ))
            })?,
            value: value.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing const value",
                    node.kind()
                ))
            })?,
        })
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum ConstType {
    IntegerType(IntegerType),
    FloatingPtType(FloatingPtType),
    FixedPtConstType(FixedPtConstType),
    CharType(CharType),
    WideCharType(WideCharType),
    BooleanType(BooleanType),
    OctetType(OctetType),
    StringType(StringType),
    WideStringType(WideStringType),
    ScopedName(ScopedName),
    SequenceType(SequenceType),
}

#[derive(Debug, Clone, PartialEq, Parser, Serialize)]
#[ts(transparent)]
pub struct Identifier(pub String);

#[derive(Debug, Clone, Parser, Serialize)]
pub struct PositiveIntConst(pub ConstExpr);
