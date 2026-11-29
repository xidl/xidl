use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopedName {
    pub name: Vec<String>,
    pub is_root: bool,
}

impl ScopedName {
    /// Renders the name with its optional root qualifier.
    pub(crate) fn idl_name(&self) -> String {
        let prefix = if self.is_root { "::" } else { "" };
        format!("{prefix}{}", self.name.join("::"))
    }

    /// Resolves this name through `scope` from the innermost outward binding.
    ///
    /// Root-qualified names are tried once without a lexical prefix; relative
    /// names try each enclosing scope before the empty scope.
    pub(crate) fn resolve_in_scope<T>(
        &self,
        scope: &[String],
        mut resolve: impl FnMut(&[String]) -> Option<T>,
    ) -> Option<T> {
        let depth = if self.is_root { 0 } else { scope.len() };
        for depth in (0..=depth).rev() {
            let mut candidate = scope[..depth].to_vec();
            candidate.extend(self.name.iter().cloned());
            if let Some(value) = resolve(&candidate) {
                return Some(value);
            }
        }
        None
    }
}

impl From<crate::typed_ast::ScopedName> for ScopedName {
    fn from(value: crate::typed_ast::ScopedName) -> Self {
        let is_root = value.node_text.starts_with("::");
        let mut parts = Vec::new();
        collect(&mut parts, &value);
        Self {
            name: parts.into_iter().map(ToOwned::to_owned).collect(),
            is_root,
        }
    }
}

fn collect<'a>(parts: &mut Vec<&'a str>, value: &'a crate::typed_ast::ScopedName) {
    if let Some(parent) = &value.scoped_name {
        collect(parts, parent);
    }
    parts.push(&value.identifier.0);
}
