//! Tree-sitter conversion traits and source buffer context for typed AST nodes.

use crate::error::ParserResult;
use std::collections::HashSet;
use tree_sitter::Node;

use super::doc_comments;

/// Shared source bytes and doc-comment cursor used while constructing typed AST nodes.
pub struct ParseContext<'a> {
    /// Original UTF-8 source buffer referenced by Tree-sitter byte ranges.
    pub source: &'a [u8],
    doc_consumed: HashSet<usize>,
}

impl<'a> ParseContext<'a> {
    /// Creates a new parse context backed by `source`.
    pub fn new(source: &'a [u8]) -> Self {
        Self {
            source,
            doc_consumed: HashSet::new(),
        }
    }

    /// Slices and validates the UTF-8 text covered by `node`.
    pub fn node_text(&self, node: &Node) -> ParserResult<&str> {
        Ok(node.utf8_text(self.source)?)
    }

    /// Consumes triple-slash doc comments immediately preceding `node`, at most once.
    pub fn take_doc_comment(&mut self, node: &Node) -> Option<String> {
        let start = node.start_byte();
        if self.doc_consumed.contains(&start) {
            return None;
        }
        let doc = doc_comments::extract(self.source, start);
        if doc.is_some() {
            self.doc_consumed.insert(start);
        }
        doc
    }
}

/// Converts a concrete Tree-sitter node into a typed IDL AST node.
pub trait FromTreeSitter<'a>: Sized {
    /// Parses `node` using `context`, returning a typed error on grammar mismatch.
    fn from_node(node: Node<'a>, context: &mut ParseContext<'a>) -> ParserResult<Self>;
}

impl<'a> FromTreeSitter<'a> for String {
    fn from_node(node: Node<'a>, context: &mut ParseContext<'a>) -> ParserResult<Self> {
        Ok(context.node_text(&node)?.to_string())
    }
}

impl<'a, T> FromTreeSitter<'a> for Box<T>
where
    T: FromTreeSitter<'a>,
{
    fn from_node(node: Node<'a>, context: &mut ParseContext<'a>) -> ParserResult<Self> {
        Ok(Box::new(T::from_node(node, context)?))
    }
}
