use std::collections::HashSet;

use crate::hir::ScopedName;

pub(super) fn resolve_struct_path(
    module_path: &[String],
    scoped_name: &ScopedName,
    names: &HashSet<Vec<String>>,
) -> Option<Vec<String>> {
    scoped_name.resolve_in_scope(module_path, |candidate| {
        names.contains(candidate).then(|| candidate.to_vec())
    })
}

pub(super) fn struct_path(module_path: &[String], ident: &str) -> Vec<String> {
    let mut path = module_path.to_vec();
    path.push(ident.to_string());
    path
}

pub(super) fn join_path(path: &[String]) -> String {
    path.join("::")
}
