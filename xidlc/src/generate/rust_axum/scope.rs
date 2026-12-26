use super::transport::{TransportTypeDef, TypeRegistry};
use crate::generate::rust::RustScopedNameResolver;
use crate::generate::rust::util::{rust_ident, rust_scoped_name};
use crate::generate::utils::scope::resolve_canonical;
use xidl_parser::hir;

/// IDL lookup scope and Rust output scope for one rendering site.
#[derive(Clone, Copy)]
pub(crate) struct TypeScope<'a> {
    pub(crate) types: &'a crate::generate::rust::RustRenderer,
    pub(crate) registry: &'a TypeRegistry,
    pub(crate) declaration: &'a [String],
    pub(crate) output: &'a [String],
}

impl<'a> TypeScope<'a> {
    pub(crate) fn new(
        registry: &'a TypeRegistry,
        module: &'a [String],
        types: &'a crate::generate::rust::RustRenderer,
    ) -> Self {
        Self {
            types,
            registry,
            declaration: module,
            output: module,
        }
    }

    pub(crate) fn in_declaration(self, declaration: &'a [String]) -> Self {
        Self {
            declaration,
            ..self
        }
    }

    pub(crate) fn resolve(self, name: &hir::ScopedName) -> Option<String> {
        resolve_canonical(self.declaration, name, |key| {
            self.registry.contains_key(key)
        })
    }

    pub(crate) fn render(self, name: &hir::ScopedName) -> String {
        self.resolve(name)
            .map(|key| Self::relative_path(self.output, &key))
            .unwrap_or_else(|| rust_scoped_name(name))
    }

    /// Map keys retain their public scalar representation and ordering traits.
    pub(crate) fn public_type(self, ty: &hir::TypeSpec) -> crate::error::IdlcResult<String> {
        self.types.type_name_with_resolver(ty, &self)
    }

    /// Expands transparent typedef aliases without crossing fixed-array declarators.
    pub(crate) fn resolve_alias(self, ty: &hir::TypeSpec) -> hir::TypeSpec {
        let mut seen = Vec::new();
        self.resolve_alias_inner(ty, &mut seen)
    }

    fn resolve_alias_inner(self, ty: &hir::TypeSpec, seen: &mut Vec<String>) -> hir::TypeSpec {
        let hir::TypeSpec::ScopedName(name) = ty else {
            return ty.clone();
        };
        let Some(key) = self.resolve(name) else {
            return ty.clone();
        };
        if seen.contains(&key) {
            return ty.clone();
        }
        let Some(TransportTypeDef::Typedef {
            ty: hir::TypedefType::TypeSpec(inner),
            declarator: hir::Declarator::SimpleDeclarator(_),
        }) = self.registry.get(key.as_str())
        else {
            return ty.clone();
        };
        seen.push(key.clone());
        let mut parent = key.split("::").map(str::to_string).collect::<Vec<_>>();
        parent.pop();
        self.in_declaration(&parent)
            .resolve_alias_inner(inner, seen)
    }

    pub(crate) fn relative_path(output: &[String], canonical: &str) -> String {
        let target = canonical.split("::").collect::<Vec<_>>();
        let common = output
            .iter()
            .zip(&target[..target.len() - 1])
            .take_while(|(a, b)| a.as_str() == **b)
            .count();
        std::iter::repeat_n("super".to_string(), output.len() - common)
            .chain(target[common..].iter().map(|part| rust_ident(part)))
            .collect::<Vec<_>>()
            .join("::")
    }
}

impl RustScopedNameResolver for TypeScope<'_> {
    fn resolve_type(&self, name: &hir::ScopedName) -> String {
        self.render(name)
    }

    fn resolve_const(&self, name: &hir::ScopedName) -> String {
        // Enum variants share the enum declaration's scope.
        if self.resolve(name).is_none()
            && let Some((variant, parent_parts)) = name.name.split_last()
            && !parent_parts.is_empty()
        {
            let parent = hir::ScopedName {
                name: parent_parts.to_vec(),
                is_root: name.is_root,
            };
            if let Some(canonical) = self.resolve(&parent) {
                return format!(
                    "{}::{}",
                    Self::relative_path(self.output, &canonical),
                    rust_ident(variant)
                );
            }
        }
        self.render(name)
    }
}
