use super::{
    ConstDcl, ConstExpr, ConstType, EnumDcl, Identifier, InterfaceKind, ScopedName,
    SimpleDeclarator, TypedefDcl,
};
use serde::Serialize;
use xidl_parser_derive::Parser;

/// Concrete `annotation_dcl` node from OMG IDL4 (`@annotation Foo { ... };`).
#[derive(Clone, Debug, Serialize)]
pub struct AnnotationDcl {
    /// Optional `local` / interface kind modifier parsed by `tree-sitter-idl`.
    pub kind: Option<InterfaceKind>,
    /// Declared annotation identifier.
    pub ident: Identifier,
    /// Body items declared inside the annotation braces.
    pub body: Vec<AnnotationBody>,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for AnnotationDcl {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        if node.kind_id() != xidl_parser_derive::node_id!("annotation_dcl") {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: annotation, expected annotation_dcl, got: {}",
                node.kind()
            )));
        }
        let mut kind = None;
        let mut ident = None;
        let mut body = Vec::new();
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("interface_kind") => {
                    kind = Some(InterfaceKind::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("identifier") => {
                    ident = Some(Identifier::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("annotation_body") => {
                    body.push(AnnotationBody::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        Ok(Self {
            kind,
            ident: ident.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing identifier",
                    node.kind()
                ))
            })?,
            body,
        })
    }
}

/// Concrete `annotation_body` item inside an `@annotation` declaration.
#[derive(Clone, Debug, Parser, Serialize)]
#[allow(clippy::large_enum_variant)]
pub enum AnnotationBody {
    /// A typed annotation parameter member.
    AnnotationMember(AnnotationMember),
    /// A nested enum declaration.
    EnumDcl(EnumDcl),
    /// A nested constant declaration.
    ConstDcl(ConstDcl),
    /// A nested typedef declaration.
    TypedefDcl(TypedefDcl),
}

/// Concrete `annotation_member` node (`[attribute] <type> <name> [default <expr>];`).
#[derive(Clone, Debug, Serialize)]
pub struct AnnotationMember {
    /// Member type node.
    pub ty: AnnotationMemberType,
    /// Member name declarator.
    pub declarator: SimpleDeclarator,
    /// Optional default value expression.
    pub default: Option<ConstExpr>,
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for AnnotationMember {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        if node.kind_id() != xidl_parser_derive::node_id!("annotation_member") {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: annotation_body, expected annotation_member, got: {}",
                node.kind()
            )));
        }
        let mut ty = None;
        let mut declarator = None;
        let mut default = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("annotation_member_type") => {
                    ty = Some(AnnotationMemberType::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("simple_declarator") => {
                    declarator = Some(SimpleDeclarator::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("const_expr") => {
                    default = Some(ConstExpr::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        Ok(Self {
            ty: ty.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing annotation_member_type",
                    node.kind()
                ))
            })?,
            declarator: declarator.ok_or_else(|| {
                crate::error::ParseError::UnexpectedNode(format!(
                    "parent: {}, got: missing simple_declarator",
                    node.kind()
                ))
            })?,
            default,
        })
    }
}

/// Concrete `annotation_member_type` node.
#[derive(Clone, Debug, Parser, Serialize)]
pub enum AnnotationMemberType {
    /// Constant-compatible primitive or sequence type.
    ConstType(ConstType),
    /// The `any` constant type keyword.
    AnyConstType(AnyConstType),
    /// A scoped type reference.
    ScopedName(ScopedName),
}

/// Concrete `any_const_type` marker node (`any`).
#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct AnyConstType;
