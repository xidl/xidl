use serde::Serialize;
use xidl_parser_derive::Parser;

use super::*;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct SignedShortInt;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct SignedLongInt;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(id = "signed_longlong_int")]
pub struct SignedLongLongInt;

#[derive(Clone, Debug, Parser, Serialize)]
pub enum UnsignedInt {
    UnsignedShortInt(UnsignedShortInt),
    UnsignedLongInt(UnsignedLongInt),
    #[ts(id = "unsigned_longlong_int")]
    UnsignedLongLongInt(UnsignedLongLongInt),
    UnsignedTinyInt(UnsignedTinyInt),
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct UnsignedTinyInt;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct BooleanType;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct FixedPtConstType;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct OctetType;

#[derive(Clone, Debug, Parser, Serialize)]
pub enum IntegerType {
    SignedInt(SignedInt),
    UnsignedInt(UnsignedInt),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum SignedInt {
    SignedShortInt(SignedShortInt),
    SignedLongInt(SignedLongInt),
    #[ts(id = "signed_longlong_int")]
    SignedLongLongInt(SignedLongLongInt),
    SignedTinyInt(SignedTinyInt),
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct SignedTinyInt;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct UnsignedShortInt;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct UnsignedLongInt;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
#[ts(id = "unsigned_longlong_int")]
pub struct UnsignedLongLongInt;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct FloatingPtType;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct CharType;

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct WideCharType;

#[derive(Clone, Debug, Parser, Serialize)]
pub struct StringType {
    pub bound: Option<PositiveIntConst>,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct WideStringType {
    pub bound: Option<PositiveIntConst>,
}

#[derive(Clone, Debug, Parser, Serialize)]
#[allow(clippy::large_enum_variant)]
pub enum TypeSpec {
    SimpleTypeSpec(SimpleTypeSpec),
    TemplateTypeSpec(TemplateTypeSpec),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum SimpleTypeSpec {
    BaseTypeSpec(BaseTypeSpec),
    ScopedName(ScopedName),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum BaseTypeSpec {
    IntegerType(IntegerType),
    FloatingPtType(FloatingPtType),
    CharType(CharType),
    WideCharType(WideCharType),
    BooleanType(BooleanType),
    OctetType(OctetType),
    AnyType(AnyType),
    ObjectType(ObjectType),
    ValueBaseType(ValueBaseType),
}

#[derive(Clone, Debug, Parser, Serialize)]
#[ts(mark)]
pub struct AnyType;

#[derive(Clone, Debug, Serialize)]
pub struct FixedPtType {
    pub integer: PositiveIntConst,
    pub fraction: PositiveIntConst,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub enum TemplateTypeSpec {
    SequenceType(SequenceType),
    StringType(StringType),
    WideStringType(WideStringType),
    FixedPtType(FixedPtType),
    MapType(MapType),
    TemplateType(TemplateType),
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct SequenceType {
    pub ty: Box<TypeSpec>,
    pub len: Option<PositiveIntConst>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MapType {
    pub key: Box<TypeSpec>,
    pub value: Box<TypeSpec>,
    pub len: Option<PositiveIntConst>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TemplateType {
    pub ident: Identifier,
    pub args: Vec<TypeSpec>,
}

#[derive(Clone, Debug, Parser, Serialize)]
pub struct ObjectType;

#[derive(Clone, Debug, Parser, Serialize)]
pub struct ValueBaseType;

impl<'a> crate::typed_ast::FromTreeSitter<'a> for FixedPtType {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        if node.kind_id() != xidl_parser_derive::node_id!("fixed_pt_type") {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "expected: fixed_pt_type, got: {}",
                node.kind()
            )));
        }
        let mut values = Vec::new();
        for ch in node.children(&mut node.walk()) {
            if ch.kind_id() == xidl_parser_derive::node_id!("positive_int_const") {
                values.push(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?);
            }
        }
        let mut iter = values.into_iter();
        let Some(integer) = iter.next() else {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: missing integer",
                node.kind()
            )));
        };
        let Some(fraction) = iter.next() else {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: missing fraction",
                node.kind()
            )));
        };
        Ok(Self { integer, fraction })
    }
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for MapType {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        if node.kind_id() != xidl_parser_derive::node_id!("map_type") {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "expected: map_type, got: {}",
                node.kind()
            )));
        }
        let mut types = Vec::new();
        let mut len = None;
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("type_spec") => {
                    types.push(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("positive_int_const") => {
                    len = Some(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        let mut iter = types.into_iter();
        let Some(key) = iter.next() else {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: missing key type",
                node.kind()
            )));
        };
        let Some(value) = iter.next() else {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: missing value type",
                node.kind()
            )));
        };
        Ok(Self {
            key: Box::new(key),
            value: Box::new(value),
            len,
        })
    }
}

impl<'a> crate::typed_ast::FromTreeSitter<'a> for TemplateType {
    fn from_node(
        node: tree_sitter::Node<'a>,
        ctx: &mut crate::typed_ast::ParseContext<'a>,
    ) -> crate::error::ParserResult<Self> {
        if node.kind_id() != xidl_parser_derive::node_id!("template_type") {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "expected: template_type, got: {}",
                node.kind()
            )));
        }
        let mut ident = None;
        let mut args = Vec::new();
        for ch in node.children(&mut node.walk()) {
            match ch.kind_id() {
                xidl_parser_derive::node_id!("identifier") => {
                    ident = Some(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?);
                }
                xidl_parser_derive::node_id!("type_spec") => {
                    args.push(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?);
                }
                _ => {}
            }
        }
        let ident = ident.ok_or_else(|| {
            crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: missing identifier",
                node.kind()
            ))
        })?;
        if args.is_empty() {
            return Err(crate::error::ParseError::UnexpectedNode(format!(
                "parent: {}, got: missing template arguments",
                node.kind()
            )));
        }
        Ok(Self { ident, args })
    }
}
