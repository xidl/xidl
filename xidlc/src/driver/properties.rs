//! Shared generator-property assembly for unit and compilation generation.

use crate::error::IdlcResult;
use crate::targets::{
    IDL_PROPERTY, TARGET_LANG_PROPERTY, XIDLC_SHORTHASH_PROPERTY, XIDLC_VERSION_PROPERTY,
};
use crate::units::{IMPORT_PROPERTY, UNIT_PATH_PROPERTY, Unit, UnitGraph};
use xidl_parser::hir::ParserProperties;
use xidl_parser::semantic::{INTEGER_IMPORTS_PROPERTY, STRUCT_FIELDS_PROPERTY};
use xidl_parser::versioning::{API_VERSION_PROPERTY, API_VERSIONS_PROPERTY};

/// Assembles the metadata and import facts every generation mode shares.
pub(super) struct GenerationProperties;

impl GenerationProperties {
    /// Root selectors cannot restrict the versions an importer may reference.
    pub(super) fn for_unit(
        graph: &UnitGraph,
        unit: &Unit,
        props: &ParserProperties,
    ) -> ParserProperties {
        let mut props = props.clone();
        if graph.is_imported(unit) {
            props.insert(crate::units::IMPORTED_PROPERTY.into(), true.into());
            props.remove(API_VERSION_PROPERTY);
            props.remove(API_VERSIONS_PROPERTY);
        }
        props
    }

    /// Adds the compiler and target metadata to `props`.
    pub(super) fn metadata(lang: &str, source: &str, props: ParserProperties) -> ParserProperties {
        let mut metadata = ParserProperties::from([
            (IDL_PROPERTY.to_owned(), source.into()),
            (TARGET_LANG_PROPERTY.to_owned(), lang.into()),
            (
                XIDLC_VERSION_PROPERTY.to_owned(),
                option_env!("XIDLC_VERSION")
                    .unwrap_or(env!("CARGO_PKG_VERSION"))
                    .into(),
            ),
            (
                XIDLC_SHORTHASH_PROPERTY.to_owned(),
                option_env!("XIDLC_GIT_HASH").unwrap_or("unknown").into(),
            ),
        ]);
        metadata.extend(props);
        metadata
    }

    /// Adds the imports, integer imports, and unit path of `unit` to `props`.
    pub(super) fn apply_unit_imports(
        graph: &UnitGraph,
        unit: &Unit,
        props: &mut ParserProperties,
    ) -> IdlcResult<()> {
        props.insert(IMPORT_PROPERTY.to_owned(), graph.import_property(unit));
        props.insert(
            INTEGER_IMPORTS_PROPERTY.to_owned(),
            serde_json::to_value(graph.integer_imports(unit))?,
        );
        let fields = graph.struct_fields(unit);
        if !fields.is_empty() {
            props.insert(
                STRUCT_FIELDS_PROPERTY.to_owned(),
                serde_json::to_value(fields)?,
            );
        }
        props.insert(UNIT_PATH_PROPERTY.to_owned(), unit.path().into());
        props.insert(
            crate::units::FROM_MANIFEST_PROPERTY.to_owned(),
            unit.is_manifest_unit().into(),
        );
        Ok(())
    }
}
