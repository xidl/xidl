#[cfg(any(
    feature = "gen-rust",
    feature = "gen-typescript",
    feature = "gen-go",
    feature = "gen-openrpc"
))]
pub mod doc;
#[cfg(feature = "gen-rust")]
pub mod filter;
#[cfg(any(
    feature = "gen-rust-axum",
    feature = "gen-typescript-jsonrpc",
    feature = "gen-typescript-rest",
    feature = "gen-go",
    feature = "gen-openapi",
    feature = "gen-openrpc",
    feature = "gen-mcp"
))]
pub mod scope;
#[cfg(any(
    feature = "gen-go-rest",
    feature = "gen-go-jsonrpc",
    feature = "gen-typescript-rest",
    feature = "gen-rust-jsonrpc"
))]
pub(crate) mod spec;
#[cfg(any(
    feature = "gen-rust-axum",
    feature = "gen-go-rest",
    feature = "gen-typescript-rest",
    feature = "gen-openapi"
))]
pub(crate) mod stream;
#[cfg(any(feature = "gen-rust", feature = "gen-typescript", feature = "gen-go"))]
pub(crate) mod templates;
#[cfg(any(
    feature = "gen-rust",
    feature = "gen-typescript",
    feature = "gen-go",
    feature = "gen-openapi",
    feature = "gen-openrpc",
    feature = "gen-mcp"
))]
pub(crate) mod union_wire;

#[cfg(any(
    feature = "gen-rust",
    feature = "gen-typescript",
    feature = "gen-go",
    feature = "gen-openrpc"
))]
pub use doc::doc_lines_from_annotations;
#[cfg(feature = "gen-rust")]
pub use filter::rust_format_filter;
#[cfg(any(feature = "gen-go-rest", feature = "gen-go-jsonrpc"))]
pub(crate) use spec::strip_interface_operations;
#[cfg(any(feature = "gen-typescript-rest", feature = "gen-rust-jsonrpc"))]
pub(crate) use spec::strip_interfaces;

/// Returns the identifier declared by `decl`.
#[cfg(any(
    feature = "gen-rust",
    feature = "gen-typescript",
    feature = "gen-go",
    feature = "gen-openapi",
    feature = "gen-openrpc",
    feature = "gen-mcp"
))]
pub(crate) fn declarator_name(decl: &xidl_parser::hir::Declarator) -> &str {
    decl.name()
}

/// Evaluates an optional positive integer bound expression to a positive `i64`.
#[cfg(feature = "gen-rust")]
pub(crate) fn positive_bound(bound: Option<&xidl_parser::hir::PositiveIntConst>) -> Option<i64> {
    bound
        .and_then(|value| xidl_parser::hir::const_expr_to_i64(&value.0))
        .filter(|value| *value > 0)
}

/// Joins `module_path` and `ident` with `.` for document-schema naming.
#[cfg(any(feature = "gen-openapi", feature = "gen-openrpc", feature = "gen-mcp"))]
pub(crate) fn dotted_scoped_name(module_path: &[String], ident: &str) -> String {
    if module_path.is_empty() {
        ident.to_string()
    } else {
        let mut parts = module_path.to_vec();
        parts.push(ident.to_string());
        parts.join(".")
    }
}

/// Imported units that `definitions` reference, by their prefixes.
///
/// The rendered definitions already spell every reference, so a prefix that
/// appears as `<prefix><separator>` is a unit the file reaches into. Targets
/// that can bring the unit into scope turn each prefix into their own import.
#[cfg(any(feature = "gen-rust", feature = "gen-typescript"))]
pub fn referenced_imports(
    properties: &xidl_parser::hir::ParserProperties,
    definitions: &[String],
    separator: &str,
) -> Vec<String> {
    crate::units::UnitImportMeta::from_properties(properties)
        .into_iter()
        .map(|import| import.prefix)
        .filter(|prefix| {
            let marker = format!("{prefix}{separator}");
            definitions
                .iter()
                .any(|definition| definition.contains(&marker))
        })
        .collect()
}

/// Prefixes of every unit `properties` imports.
#[cfg(feature = "gen-typescript")]
pub fn imported_units(properties: &xidl_parser::hir::ParserProperties) -> Vec<String> {
    crate::units::UnitImportMeta::from_properties(properties)
        .into_iter()
        .map(|import| import.prefix)
        .collect()
}

/// Whether any annotation carries the given name (e.g. `http`, `header`).
#[cfg(any(
    feature = "gen-rust",
    feature = "gen-openapi",
    feature = "gen-openrpc",
    feature = "gen-go",
    feature = "gen-mcp"
))]
pub use xidl_parser::hir::has_annotation;

#[cfg(feature = "gen-go")]
use convert_case::{Case, Casing};

/// Normalizes an identifier into a valid Go package name.
#[cfg(feature = "gen-go")]
pub fn go_package_name(value: &str) -> String {
    let mut out = value.to_case(Case::Snake);
    out = out.replace('-', "_");
    if out.is_empty() {
        "xidl".to_string()
    } else {
        out
    }
}
