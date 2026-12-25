use crate::hir::Definition;

/// Callback used during HIR lowering to splice versioned `#include` directives.
pub(crate) trait VersionedIncludeExpander {
    /// Splices the projected definitions for `raw_path` into `out`.
    fn expand(
        &mut self,
        raw_path: &str,
        out: &mut Vec<Definition>,
    ) -> crate::error::ParserResult<()>;
}
