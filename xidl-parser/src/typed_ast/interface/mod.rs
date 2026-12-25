use crate::typed_ast::ScopedName;
use serde::Serialize;

use super::{AnnotationAppl, ConstDcl, ExceptDcl, Identifier, SimpleDeclarator, TypeDcl, TypeSpec};
use xidl_parser_derive::Parser;

#[derive(Clone, Debug, Serialize)]
pub struct InterfaceDcl {
    pub annotations: Vec<AnnotationAppl>,
    pub decl: InterfaceDclInner,
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(transparent)]
pub enum InterfaceDclInner {
    InterfaceForwardDcl(InterfaceForwardDcl),
    InterfaceDef(InterfaceDef),
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for InterfaceDcl {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(
            node.kind_id(),
            xidl_parser_derive::node_id!("interface_dcl")
        );
        let mut annotations = vec![];
        let mut decl = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("interface_def")
                | xidl_parser_derive::node_id!("interface_forward_dcl") => {
                    decl = Some(InterfaceDclInner::from_node(ch, ctx)?);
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
                    "parent: {}, got: missing interface decl",
                    node.kind()
                ))
            })?,
        })
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct InterfaceForwardDcl {
    pub kind: InterfaceKind,
    pub ident: Identifier,
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct InterfaceKind;

#[derive(Clone, Debug, Parser, Serialize)]
pub struct InterfaceDef {
    pub header: InterfaceHeader,
    pub interface_body: Option<InterfaceBody>,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct InterfaceHeader {
    pub kind: InterfaceKind,
    pub ident: Identifier,
    pub parent: Option<InterfaceInheritanceSpec>,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct InterfaceInheritanceSpec(pub Vec<InterfaceName>);

#[derive(Clone, Debug, Parser, Serialize)]
pub struct InterfaceName(pub ScopedName);

#[derive(Clone, Debug, Parser, Serialize)]
pub struct InterfaceBody(pub Vec<Export>);

#[derive(Clone, Debug, Parser, Serialize)]
pub enum Export {
    OpDcl(OpDcl),
    AttrDcl(AttrDcl),
    TypeDcl(TypeDcl),
    ConstDcl(ConstDcl),
    ExceptDcl(ExceptDcl),
}

#[derive(Clone, Debug, Serialize)]
pub struct OpDcl {
    pub annotations: Vec<AnnotationAppl>,
    pub ty: OpTypeSpec,
    pub ident: Identifier,
    pub parameter: Option<ParameterDcls>,
    pub raises: Option<RaisesExpr>,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for OpDcl {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("op_dcl"));
        let mut annotations = Vec::new();
        let mut ty = None;
        let mut ident = None;
        let mut parameter = None;
        let mut raises = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("op_type_spec") => {
                    ty = Some(OpTypeSpec::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("identifier") => {
                    ident = Some(Identifier::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("parameter_dcls") => {
                    parameter = Some(ParameterDcls::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("raises_expr") => {
                    raises = Some(RaisesExpr::from_node(ch, ctx)?);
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
                    "parent: {}, got: missing op type",
                    node.kind()
                ))
            })?,
            ident: ident.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing identifier",
                    node.kind()
                ))
            })?,
            parameter,
            raises,
        })
    }
}
#[derive(Clone, Debug, Serialize)]
#[allow(clippy::large_enum_variant)]
pub enum OpTypeSpec {
    Void,
    TypeSpec(TypeSpec),
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for OpTypeSpec {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        let child = node.children(&mut node.walk()).next().ok_or_else(|| {
            crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: missing operation type",
                node.kind()
            ))
        })?;
        if ctx.node_text(&child)? == "void" {
            return Ok(Self::Void);
        }
        match child.kind_id() {
            xidl_parser_derive::node_id!("type_spec") => Ok(Self::TypeSpec(
                crate::typed_ast::FromTreeSitter::from_node(child, ctx)?,
            )),
            _ => Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: {}",
                node.kind(),
                child.kind()
            ))),
        }
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct ParameterDcls(pub Vec<ParamDcl>);

#[derive(Clone, Debug, Serialize)]
pub struct ParamDcl {
    pub annotations: Vec<AnnotationAppl>,
    pub attr: Option<ParamAttribute>,
    pub ty: TypeSpec,
    pub declarator: SimpleDeclarator,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for ParamDcl {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("param_dcl"));
        let mut annotations = Vec::new();
        let mut attr = None;
        let mut ty = None;
        let mut declarator = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("param_attribute") => {
                    attr = Some(ParamAttribute::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("type_spec") => {
                    ty = Some(TypeSpec::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("simple_declarator") => {
                    declarator = Some(SimpleDeclarator::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        if let Some(doc) = ctx.take_doc_comment(&node) {
            annotations.insert(0, AnnotationAppl::doc(doc));
        }
        Ok(Self {
            annotations,
            attr,
            ty: ty.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing type spec",
                    node.kind()
                ))
            })?,
            declarator: declarator.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing simple declarator",
                    node.kind()
                ))
            })?,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ParamAttribute(pub String);

impl<'a> crate::typed_ast::FromTreeSitter<'a> for ParamAttribute {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(
            node.kind_id(),
            xidl_parser_derive::node_id!("param_attribute")
        );

        Ok(Self(ctx.node_text(&node)?.to_string()))
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct RaisesExpr(pub Vec<ScopedName>);

#[derive(Clone, Debug, Serialize)]
pub struct AttrDcl {
    pub annotations: Vec<AnnotationAppl>,
    pub decl: AttrDclInner,
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(transparent)]
pub enum AttrDclInner {
    ReadonlyAttrSpec(ReadonlyAttrSpec),
    AttrSpec(AttrSpec),
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for AttrDcl {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("attr_dcl"));
        let mut annotations = vec![];
        let mut decl = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("readonly_attr_spec")
                | xidl_parser_derive::node_id!("attr_spec") => {
                    decl = Some(AttrDclInner::from_node(ch, ctx)?);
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
                    "parent: {}, got: missing attr decl",
                    node.kind()
                ))
            })?,
        })
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct ReadonlyAttrSpec {
    pub ty: TypeSpec,
    pub declarator: ReadonlyAttrDeclarator,
}

/// Readonly attribute names, with an optional raises clause on one name.
#[derive(Clone, Debug, Serialize)]
pub enum ReadonlyAttrDeclarator {
    SimpleDeclarator(Vec<SimpleDeclarator>),
    WithRaises {
        declarator: SimpleDeclarator,
        raises: RaisesExpr,
    },
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct AttrSpec {
    pub type_spec: TypeSpec,
    pub declarator: AttrDeclarator,
}

#[derive(Clone, Debug, Serialize)]
pub enum AttrDeclarator {
    SimpleDeclarator(Vec<SimpleDeclarator>),
    WithRaises {
        declarator: SimpleDeclarator,
        raises: AttrRaisesExpr,
    },
}

#[derive(Clone, Debug, Serialize)]
pub enum AttrRaisesExpr {
    Case1(GetExcepExpr, Option<SetExcepExpr>),
    SetExcepExpr(SetExcepExpr),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct GetExcepExpr {
    pub expr: ExceptionList,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct SetExcepExpr {
    pub expr: ExceptionList,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct ExceptionList(pub Vec<ScopedName>);

mod attrs;
