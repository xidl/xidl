use super::TypeDeclarations;
use crate::hir;

impl TypeDeclarations<'_> {
    /// Resolves a (module path, identifier) pair for a scoped name written
    /// inside `module_path`, walking outward through enclosing modules.
    pub(in crate::rest_hir) fn resolve_scoped_definition<'a, T>(
        items: impl Iterator<Item = (&'a [String], &'a T)>,
        module_path: &[String],
        scoped: &hir::ScopedName,
        ident_of: impl Fn(&T) -> &str,
    ) -> Option<&'a T> {
        let items: Vec<(&'a [String], &'a T)> = items.collect();
        scoped.resolve_in_scope(module_path, |candidate| {
            let (ident, prefix) = candidate.split_last()?;
            items
                .iter()
                .find(|(path, item)| *path == prefix && ident_of(item) == ident)
                .map(|(_, item)| *item)
        })
    }
}
