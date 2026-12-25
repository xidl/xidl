//! Built-in HTTP runtime declarations constructed directly from `xidl_http`.

use crate::hir::{Annotation, ConstrTypeDcl, Definition, EnumDcl, Enumerator, TypeDcl};

#[cfg(test)]
mod tests;

/// Resolves shared runtime declarations without adding them to user models.
pub(crate) struct HttpBuiltins;

impl HttpBuiltins {
    /// Builds the built-in HTTP runtime declarations from [`xidl_http::ContentType::ALL`].
    pub(crate) fn load() -> Vec<Definition> {
        let member = xidl_http::ContentType::ALL
            .iter()
            .map(|content_type| Enumerator {
                annotations: vec![Annotation::Rename {
                    name: content_type.as_str().to_string(),
                }],
                ident: content_type.idl_name().to_string(),
            })
            .collect();
        vec![Definition::TypeDcl(TypeDcl::ConstrTypeDcl(
            ConstrTypeDcl::EnumDcl(EnumDcl {
                annotations: Vec::new(),
                ident: "ContentType".to_string(),
                member,
            }),
        ))]
    }
}
