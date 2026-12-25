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
    feature = "gen-typescript-rest",
    feature = "gen-go",
    feature = "gen-openapi"
))]
pub mod scope;
#[cfg(any(
    feature = "gen-go-rest",
    feature = "gen-typescript-rest",
    feature = "gen-rust-jsonrpc"
))]
pub(crate) mod spec;
#[cfg(any(
    feature = "gen-go-rest",
    feature = "gen-typescript-rest",
    feature = "gen-openapi"
))]
pub(crate) mod stream;
#[cfg(any(
    feature = "gen-rust",
    feature = "gen-typescript",
    feature = "gen-go",
    feature = "gen-openapi"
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
#[cfg(feature = "gen-go-rest")]
pub(crate) use spec::strip_interface_operations;
#[cfg(any(feature = "gen-typescript-rest", feature = "gen-rust-jsonrpc"))]
pub(crate) use spec::strip_interfaces;

/// Imported units that `definitions` reference, by their prefixes.
///
/// The rendered definitions already spell every reference, so a prefix that
/// appears as `<prefix><separator>` is a unit the file reaches into. Targets
/// that can bring the unit into scope turn each prefix into their own import.
#[cfg(any(
    feature = "gen-rust-axum",
    feature = "gen-rust-jsonrpc",
    feature = "gen-typescript"
))]
pub fn referenced_imports(
    properties: &xidl_parser::hir::ParserProperties,
    definitions: &[String],
    separator: &str,
) -> Vec<String> {
    let Some(imports) = properties
        .get(crate::units::IMPORT_PROPERTY)
        .and_then(serde_json::Value::as_array)
    else {
        return Vec::new();
    };
    imports
        .iter()
        .filter_map(|import| import.get("prefix"))
        .filter_map(serde_json::Value::as_str)
        .filter(|prefix| {
            let marker = format!("{prefix}{separator}");
            definitions
                .iter()
                .any(|definition| definition.contains(&marker))
        })
        .map(str::to_string)
        .collect()
}

/// Prefixes of every unit `properties` imports.
#[cfg(feature = "gen-typescript")]
pub fn imported_units(properties: &xidl_parser::hir::ParserProperties) -> Vec<String> {
    properties
        .get(crate::units::IMPORT_PROPERTY)
        .and_then(serde_json::Value::as_array)
        .map(|imports| {
            imports
                .iter()
                .filter_map(|import| import.get("prefix"))
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether any annotation carries the given name (e.g. `http`, `header`).
#[cfg(any(feature = "gen-rust", feature = "gen-openapi", feature = "gen-go"))]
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
