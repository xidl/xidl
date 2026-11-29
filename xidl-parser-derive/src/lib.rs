mod name;
mod node_id;
mod parser;

use proc_macro::TokenStream;

/// Derives the Tree-sitter `FromTreeSitter` mapping for a node shape.
///
/// Supports `#[ts(...)]` attributes for node ids, transparent wrappers,
/// text captures, and marker types.
#[proc_macro_derive(Parser, attributes(ts))]
pub fn derive_parser(input: TokenStream) -> TokenStream {
    parser::tree_sitter_parser(input)
}

/// Expands to the numeric Tree-sitter kind id for a node name.
///
/// Emits a compile error when the grammar has no such node.
#[proc_macro]
pub fn node_id(input: TokenStream) -> TokenStream {
    node_id::expand(input)
}

/// Expands to the Tree-sitter field name for a numeric field id.
///
/// Emits a compile error when the grammar has no such field.
#[proc_macro]
pub fn name(input: TokenStream) -> TokenStream {
    name::expand(input)
}
