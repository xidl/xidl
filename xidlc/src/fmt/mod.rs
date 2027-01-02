mod actions;
mod formatter;
mod helpers;
mod indent;
#[cfg(test)]
mod tests;
#[cfg(any(feature = "gen-typescript-rest", feature = "gen-typescript-jsonrpc"))]
mod typescript;
mod whitespace;

pub use whitespace::WhitespaceFormatter;

use crate::diagnostic::DiagnosticRunner;
#[cfg(any(feature = "gen-rust", feature = "cli"))]
use crate::error::IdlcError;
use crate::error::IdlcResult;
use std::collections::HashMap;

use self::helpers::{build_gap, collect_tokens, ensure_trailing_newline};

const IDL_QUERY: &str = include_str!("queries/idl.scm");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InsertKind {
    AppendSpace,
    PrependSpace,
    AppendNewline,
    PrependNewline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Token {
    pub(super) start: usize,
    pub(super) end: usize,
}

#[derive(Clone, Debug)]
struct FormatConfig<'a> {
    language: tree_sitter::Language,
    query_source: &'a str,
    label: &'a str,
    preserve_inline_ws: bool,
    indent_parens: bool,
    normalize_indent: bool,
}

#[derive(Debug, Default)]
pub(super) struct QueryActions {
    pub(super) append: HashMap<usize, Vec<InsertKind>>,
    pub(super) prepend: HashMap<usize, Vec<InsertKind>>,
    pub(super) indent_pre: HashMap<usize, i32>,
    pub(super) indent_post: HashMap<usize, i32>,
    pub(super) comments: HashMap<usize, usize>,
}

pub(super) struct Formatter<'a> {
    config: FormatConfig<'a>,
}

/// Formats an in-memory IDL source string using the default filename.
pub fn format_idl_source(source: &str) -> IdlcResult<String> {
    format_idl_source_with_name(source, "input.idl")
}

/// Formats an IDL source string and reports syntax errors against `filename`.
pub fn format_idl_source_with_name(source: &str, filename: &str) -> IdlcResult<String> {
    DiagnosticRunner::new_idl().run(source, filename)?;
    Formatter::new(FormatConfig {
        language: tree_sitter_idl::language(),
        query_source: IDL_QUERY,
        label: "idl",
        preserve_inline_ws: false,
        indent_parens: true,
        normalize_indent: true,
    })
    .format(source)
    .map(|output| ensure_trailing_newline(&output))
}

/// Parses generated Rust source and re-prints it with canonical formatting.
#[cfg(any(feature = "gen-rust", feature = "cli"))]
pub fn format_rust_source(source: &str) -> IdlcResult<String> {
    let syntax_tree = syn::parse_file(source)
        .map_err(|err| IdlcError::Fmt(format!("invalid rust source: {err}")))?;
    Ok(prettyplease::unparse(&syntax_tree))
}

/// Parses generated TypeScript source and re-prints it with canonical formatting.
#[cfg(any(feature = "gen-typescript-rest", feature = "gen-typescript-jsonrpc"))]
pub fn format_typescript_source(source: &str) -> IdlcResult<String> {
    typescript::format_typescript_source(source)
}

fn push_action(actions: &mut HashMap<usize, Vec<InsertKind>>, pos: usize, kind: InsertKind) {
    actions.entry(pos).or_default().push(kind);
}

fn mark_comment(actions: &mut QueryActions, start: usize, end: usize) {
    actions.comments.insert(start, end);
    push_action(&mut actions.prepend, start, InsertKind::PrependNewline);
    push_action(&mut actions.append, end, InsertKind::AppendNewline);
}

fn add_indent(map: &mut HashMap<usize, i32>, pos: usize, delta: i32) {
    *map.entry(pos).or_insert(0) += delta;
}

fn append_comment(
    output: &mut String,
    source: &str,
    span: std::ops::Range<usize>,
    indent_level: i32,
) {
    if !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
    }
    for _ in 0..indent_level {
        output.push_str(helpers::INDENT);
    }
    output.push_str(source[span].trim());
    output.push('\n');
}
