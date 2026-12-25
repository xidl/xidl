use crate::error::ParserResult;
use crate::hir::{Definition, NoopVersionedIncludes, Specification};

#[cfg(test)]
mod tests;

/// Resolves shared runtime declarations without adding them to user models.
pub(crate) struct HttpBuiltins;

impl HttpBuiltins {
    /// Parses and lowers the built-in HTTP runtime declarations.
    pub(crate) fn load() -> ParserResult<Vec<Definition>> {
        let typed = crate::parser::parser_text(xidl_http::ContentType::IDL)?;
        let mut includes = NoopVersionedIncludes;
        Ok(Specification::lower_raw(typed, &mut includes)?.0)
    }
}
