use super::IMPORT_PROPERTY;
use super::path::UnitPath;
use super::refs::{PreparedSource, UnitRef};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use xidl_parser::hir::ParserProperties;
use xidl_parser::semantic::MapSources;
use xidl_parser::typed_ast;

/// Serialized import metadata carried through [`IMPORT_PROPERTY`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitImportMeta {
    /// Reference prefix the importing unit writes for this unit.
    pub prefix: String,
    /// Import path as written in the source.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// Path the imported unit has inside the mount or directory tree.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// File path the import resolved to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// API version bound by the import declaration, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Canonical enum and bitmask members exposed by the imported unit.
    #[serde(default)]
    pub members: Vec<String>,
    /// Version member names declared by the imported unit.
    #[serde(default)]
    pub versions: Vec<String>,
    /// Imported declarations that contribute dynamic map keys when flattened.
    #[serde(default, skip_serializing_if = "MapSources::is_empty")]
    pub maps: MapSources,
}

impl UnitImportMeta {
    /// Deserializes all unit imports stored under [`IMPORT_PROPERTY`].
    pub fn try_from_properties(
        properties: &ParserProperties,
    ) -> Result<Vec<Self>, serde_json::Error> {
        let Some(value) = properties.get(IMPORT_PROPERTY) else {
            return Ok(Vec::new());
        };
        serde_json::from_value(value.clone())
    }

    /// Reads all valid unit imports stored under [`IMPORT_PROPERTY`], ignoring absent entries.
    pub fn from_properties(properties: &ParserProperties) -> Vec<Self> {
        Self::try_from_properties(properties).unwrap_or_default()
    }
}

/// One resolved import of a unit.
#[derive(Debug, Clone)]
pub struct ImportSpec {
    prefix: String,
    version: Option<String>,
    path: String,
    file: PathBuf,
    pub(super) unit_path: UnitPath,
}

/// Values needed to construct one resolved import.
pub(super) struct ImportSpecParts {
    /// Reference prefix the importing unit writes for this unit.
    pub(super) prefix: String,
    /// API version bound by the import, when it carried a selector.
    pub(super) version: Option<String>,
    /// Import path as written in the source.
    pub(super) path: String,
    /// File the import resolved to.
    pub(super) file: PathBuf,
    /// Path the imported unit has inside the mount or directory tree.
    pub(super) unit_path: UnitPath,
}

impl ImportSpec {
    /// Creates a resolved import.
    pub(super) fn new(parts: ImportSpecParts) -> Self {
        Self {
            prefix: parts.prefix,
            version: parts.version,
            path: parts.path,
            file: parts.file,
            unit_path: parts.unit_path,
        }
    }

    /// Reference prefix the importing unit writes for this unit.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// API version bound by the import, when it carried a selector.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// Import path as written in the source.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// File the import resolved to.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Path the imported unit has inside the mount or directory tree.
    ///
    /// A dependency resolved through the `timestamp` mount of
    /// `#include "timestamp/lib.idl"` reports `timestamp/lib.idl`, and a
    /// relative import reports the path as written.
    pub fn unit_path(&self) -> &str {
        self.unit_path.as_str()
    }

    /// Converts this resolved import into typed generator metadata.
    pub(super) fn to_meta(&self) -> UnitImportMeta {
        UnitImportMeta {
            prefix: self.prefix.clone(),
            path: self.path.clone(),
            unit: self.unit_path().to_owned(),
            file: self.file.to_string_lossy().into_owned(),
            version: self.version.clone(),
            members: Vec::new(),
            versions: Vec::new(),
            maps: MapSources::default(),
        }
    }
}

/// One compilation unit of an import graph.
#[derive(Debug, Clone)]
pub struct Unit {
    file: PathBuf,
    prefix: String,
    imports: Vec<ImportSpec>,
    prepared: PreparedSource,
    typed_ast: typed_ast::Specification,
    path: UnitPath,
}

/// Values needed to register one fully parsed compilation unit.
pub(super) struct UnitParts {
    /// File the unit is read from.
    pub(super) file: PathBuf,
    /// Reference prefix of the unit.
    pub(super) prefix: String,
    /// Imports the unit declares.
    pub(super) imports: Vec<ImportSpec>,
    /// Source prepared for generation.
    pub(super) prepared: PreparedSource,
    /// Parsed specification matching the prepared source.
    pub(super) typed_ast: typed_ast::Specification,
    /// Path the unit has inside the mount tree.
    pub(super) path: UnitPath,
}

impl Unit {
    /// Creates a unit from its parsed parts.
    pub(super) fn new(parts: UnitParts) -> Self {
        Self {
            file: parts.file,
            prefix: parts.prefix,
            imports: parts.imports,
            prepared: parts.prepared,
            typed_ast: parts.typed_ast,
            path: parts.path,
        }
    }

    /// File the unit is read from.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Reference prefix of the unit, such as `timestamp`.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Path the unit has inside the mount or directory tree.
    ///
    /// A unit imported as `timestamp` reports `timestamp/index.idl`, and a root
    /// input reports the path it was given, so a target that mirrors the tree
    /// can lay its output out the same way.
    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    pub(crate) fn is_manifest_unit(&self) -> bool {
        matches!(self.path, UnitPath::Manifest(_))
    }

    /// Imports this unit declares, resolved and deduplicated.
    pub fn imports(&self) -> &[ImportSpec] {
        &self.imports
    }

    /// Import that binds `prefix`, when this unit imports that name.
    pub fn import(&self, prefix: &str) -> Option<&ImportSpec> {
        self.imports.iter().find(|import| import.prefix() == prefix)
    }

    /// Source handed to generation, with bound versions spelled out.
    pub fn source(&self) -> &str {
        self.prepared.source()
    }

    /// Parsed specification matching [`Self::source`].
    pub fn typed_ast(&self) -> &typed_ast::Specification {
        &self.typed_ast
    }

    /// References this unit makes into other units.
    pub fn refs(&self) -> &[UnitRef] {
        self.prepared.refs()
    }

    /// Input path handed to generation.
    ///
    /// A unit named after a directory (`import "pkg"`) is generated as
    /// `pkg.<ext>` so the artifact matches the prefix every reference uses.
    pub fn generation_input(&self) -> PathBuf {
        let stem = self.file.file_stem().and_then(|stem| stem.to_str());
        if stem == Some(self.prefix.as_str()) {
            return self.file.clone();
        }
        self.file.with_file_name(format!("{}.idl", self.prefix))
    }

    /// Typed import metadata for every import declared by this unit.
    pub fn import_meta(&self) -> Vec<UnitImportMeta> {
        self.imports.iter().map(ImportSpec::to_meta).collect()
    }

    /// The `xidl_imports` property a generator target reads.
    pub fn import_property(&self) -> serde_json::Value {
        serde_json::to_value(self.import_meta())
            .unwrap_or_else(|_| serde_json::Value::Array(vec![]))
    }
}
