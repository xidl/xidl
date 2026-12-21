//! Names used by Rust unions.

use convert_case::{Case, Casing};

/// Rust variant identifier for a built-in HTTP content type.
pub fn http_union_case_ident(ident: &str) -> String {
    ident
        .strip_prefix("r#")
        .unwrap_or(ident)
        .to_case(Case::Pascal)
}
