//! Imported compilation units.
//!
//! An `import "pkg"` declaration names another compilation unit instead of
//! copying it. The compiler reads every unit it reaches, generates each one
//! independently, and hands the importing unit the prefixes its references use.
//! A directory import resolves to the `index.idl` inside it, a `@<version>`
//! suffix binds the default API version of that unit, and a cycle between units
//! is an error.

mod builder;
mod error;
mod graph;
mod interface;
mod maps;
mod path;
mod refs;
mod scan;
mod spec;

#[cfg(test)]
mod tests;

pub use error::ImportError;
pub use graph::UnitGraph;
#[cfg(feature = "gen-openapi")]
pub(crate) use maps::MapKind;
pub use maps::MapSources;
pub use path::ImportPath;
pub use refs::UnitRef;
pub use spec::{ImportSpec, Unit};

/// Generator property that carries a unit's resolved imports into its target.
pub const IMPORT_PROPERTY: &str = "xidl_imports";

/// A dependency exports its named declarations for sibling documents.
pub(crate) const IMPORTED_PROPERTY: &str = "xidl_imported";

/// Generator property that carries the unit's own path inside the mount tree.
pub const UNIT_PATH_PROPERTY: &str = "xidl_unit_path";

/// Whether a unit was resolved through a library manifest.
pub(crate) const FROM_MANIFEST_PROPERTY: &str = "xidl_from_manifest";
