use super::*;
use serde::Serialize;

#[derive(Clone, Debug, Parser, Serialize)]
pub struct EnumDcl {
    pub ident: Identifier,
    pub member: Vec<Enumerator>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Enumerator {
    pub annotations: Vec<AnnotationAppl>,
    pub ident: Identifier,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for Enumerator {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("enumerator"));
        let mut annotations = Vec::new();
        let mut ident = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("identifier") => {
                    ident = Some(Identifier::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        if let Some(doc) = ctx.take_doc_comment(&node) {
            annotations.insert(0, AnnotationAppl::doc(doc));
        }
        Ok(Self {
            annotations,
            ident: ident.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing identifier",
                    node.kind()
                ))
            })?,
        })
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum UnionDcl {
    UnionDef(UnionDef),
    UnionForwardDcl(UnionForwardDcl),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct UnionDef {
    pub ident: Identifier,
    pub switch_type_spec: SwitchTypeSpec,
    pub case: Vec<Case>,
}
#[derive(Clone, Debug, Parser, Serialize)]
pub struct UnionForwardDcl(pub Identifier);

#[derive(Clone, Debug, Parser, Serialize)]
pub struct Case {
    pub label: Vec<CaseLabel>,
    pub element: ElementSpec,
}

#[derive(Clone, Debug, Serialize)]
pub enum CaseLabel {
    Case(ConstExpr),
    Default,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for CaseLabel {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("case_label"));
        for ch in node.children(&mut node.walk()) {
            if ch.kind_id() == xidl_parser_derive::node_id!("const_expr") {
                return Ok(Self::Case(ConstExpr::from_node(ch, ctx)?));
            }
        }

        let text = ctx.node_text(&node)?.trim();
        if text.starts_with("default") {
            return Ok(Self::Default);
        }

        Err(crate::error::ParseError::UnexpectedNode(format!(
            "parent: {}, got: missing case label",
            node.kind()
        )))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ElementSpec {
    pub annotations: Vec<AnnotationAppl>,
    pub ty: ElementSpecTy,
    pub value: Declarator,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for ElementSpec {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        assert_eq!(node.kind_id(), xidl_parser_derive::node_id!("element_spec"));
        let mut annotations = vec![];
        let mut ty = None;
        let mut value = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_appl")
                | xidl_parser_derive::node_id!("extend_annotation_appl") => {
                    annotations.push(AnnotationAppl::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("type_spec")
                | xidl_parser_derive::node_id!("constr_type_dcl") => {
                    ty = Some(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("declarator") => {
                    value = Some(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?);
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
                    "parent: {}, got: missing element type",
                    node.kind()
                ))
            })?,
            value: value.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing element declarator",
                    node.kind()
                ))
            })?,
        })
    }
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(transparent)]
pub enum ElementSpecTy {
    TypeSpec(TypeSpec),
    ConstrTypeDcl(ConstrTypeDcl),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum SwitchTypeSpec {
    IntegerType(IntegerType),
    CharType(CharType),
    WideCharType(WideCharType),
    BooleanType(BooleanType),
    ScopedName(ScopedName),
    OctetType(OctetType),
}
