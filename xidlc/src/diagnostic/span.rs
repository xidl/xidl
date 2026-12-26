//! UTF-8 1-based line and column coordinate conversion for source byte spans.

use std::ops::Range;

/// 1-based UTF-8 line and column position within source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourcePosition {
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl SourcePosition {
    pub(crate) fn from_offset(source: &str, offset: usize) -> Option<Self> {
        let prefix = source.get(..offset)?;
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .map_or(1, |tail| tail.chars().count() + 1);
        Some(Self { line, column })
    }
}

/// 1-based UTF-8 start and exclusive end coordinates for a valid non-empty span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourceRegion {
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) end_line: usize,
    pub(crate) end_column: usize,
}

impl SourceRegion {
    pub(crate) fn from_span(source: &str, span: &Range<usize>) -> Option<Self> {
        if span.is_empty() || source.get(span.clone()).is_none() {
            return None;
        }
        let start = SourcePosition::from_offset(source, span.start)?;
        let end = SourcePosition::from_offset(source, span.end)?;
        Some(Self {
            line: start.line,
            column: start.column,
            end_line: end.line,
            end_column: end.column,
        })
    }
}
