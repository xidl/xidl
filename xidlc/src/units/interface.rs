//! The declarations one unit exposes to the units that import it.

use super::error::ImportError;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use xidl_parser::hir;
use xidl_parser::pipeline::Pipeline;
use xidl_parser::semantic::IntegerExports;
use xidl_parser::semantic::wire_shape::{RemainingKeys, WireDocument, WireExports, WireShapes};
use xidl_parser::typed_ast;
use xidl_parser::versioning::VersioningRecord;

/// What one compilation unit exposes to its importers.
///
/// A versioned unit exposes one set of names per API version, which is what a
/// reference such as `timestamp::v1::Instant` is checked against. An
/// unversioned unit exposes one set for every reference.
#[derive(Debug, Clone)]
pub struct UnitInterface {
    per_version: BTreeMap<String, hir::DeclarationNames>,
    aliases: BTreeMap<String, String>,
    unversioned: Option<hir::DeclarationNames>,
    members: BTreeSet<String>,
    integer_exports: IntegerExports,
    wire_shapes: WireExports,
}

impl UnitInterface {
    /// Adds semantic member and timeline metadata to an import binding.
    pub(super) fn enrich_import(&self, import: &mut serde_json::Map<String, serde_json::Value>) {
        import.insert("members".into(), self.members().iter().cloned().collect());
        import.insert("versions".into(), self.versions().into_iter().collect());
        let shapes = self
            .wire_shapes
            .iter()
            .filter(|(_, shape)| !matches!(shape.remaining, RemainingKeys::Ignore))
            .collect::<BTreeMap<_, _>>();
        if !shapes.is_empty() {
            import.insert("wire_shapes".into(), serde_json::json!(shapes));
        }
    }

    /// Reads one dependency after its own imports have been indexed.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError::Parse`] when the unit cannot be read as IDL, so a
    /// broken dependency is reported against the file that holds it.
    pub(super) fn of(
        unit: &super::spec::Unit,
        mounts: &BTreeMap<String, PathBuf>,
        interfaces: &BTreeMap<String, Self>,
    ) -> Result<Self, ImportError> {
        let path = unit.file();
        let spec = Self::lower(unit.typed_ast().clone(), path, mounts)?;
        let exports = |spec: &hir::Specification, version| {
            let document = WireDocument {
                unit: unit.prefix().to_owned(),
                version,
            };
            let imports = unit.imports().iter().filter_map(|import| {
                let prefix = import.prefix();
                Some((prefix, &interfaces.get(prefix)?.wire_shapes))
            });
            WireShapes::new(spec).exports(document, imports)
        };
        let record = VersioningRecord::analyze(&spec).map_err(|err| Self::error(path, err))?;
        let mut integer_exports = IntegerExports::default();
        let mut members = BTreeSet::new();
        let Some(record) = record else {
            integer_exports.record(&spec, None);
            Self::collect_members(&spec, &mut members);
            return Ok(Self {
                per_version: BTreeMap::new(),
                aliases: BTreeMap::new(),
                unversioned: Some(hir::DeclarationNames::collect(&spec.0)),
                members,
                integer_exports,
                wire_shapes: exports(&spec, None),
            });
        };
        let mut wire_shapes = BTreeMap::new();
        let mut per_version = BTreeMap::new();
        let mut aliases = BTreeMap::new();
        for (id, definition) in record.timeline().iter() {
            let projected = record
                .project_source(&spec, id)
                .map_err(|err| Self::error(path, err))?;
            integer_exports.record(&projected, Some(definition));
            wire_shapes.extend(exports(&projected, Some(definition.ident.clone())));
            Self::collect_members(&projected, &mut members);
            per_version.insert(
                definition.ident.clone(),
                hir::DeclarationNames::collect(&projected.0),
            );
            aliases.insert(definition.value.clone(), definition.ident.clone());
        }
        Ok(Self {
            per_version,
            aliases,
            unversioned: None,
            members,
            integer_exports,
            wire_shapes,
        })
    }

    /// Checks one reference against the interface of the unit it names.
    pub(super) fn check(
        &self,
        unit: &super::spec::Unit,
        target: &super::spec::Unit,
        reference: &super::refs::UnitRef,
    ) -> Result<(), ImportError> {
        let importer = unit.file().to_path_buf();
        let referenced = target.file().to_path_buf();
        let written = reference.qualified();
        let declared = |version: Option<&str>| self.declares(version, &reference.path());
        match reference.version() {
            Some(scope)
                if !self.is_versioned()
                    && self.declares(None, &format!("{scope}::{}", reference.path())) =>
            {
                Ok(())
            }
            Some(version) if !self.is_versioned() => Err(ImportError::UnexpectedVersion {
                importer,
                unit: referenced,
                reference: written,
                version: version.to_string(),
            }),
            Some(version) if !self.knows_version(version) => Err(ImportError::UnknownVersion {
                importer,
                unit: referenced,
                reference: written,
                version: version.to_string(),
                versions: self.versions(),
            }),
            Some(version) if !declared(Some(version)) => Err(ImportError::UnknownType {
                importer,
                unit: referenced,
                reference: written,
                version: Some(version.to_string()),
            }),
            Some(_) => Ok(()),
            None if self.is_versioned() => Err(ImportError::MissingVersion {
                importer,
                unit: referenced,
                reference: written,
                versions: self.versions(),
            }),
            None if !declared(None) => Err(ImportError::UnknownType {
                importer,
                unit: referenced,
                reference: written,
                version: None,
            }),
            None => Ok(()),
        }
    }

    /// Source declarations remain unevaluated until a consumer selects a version.
    pub(super) fn integer_exports(&self) -> &IntegerExports {
        &self.integer_exports
    }

    /// Whether the unit declares an API version timeline.
    pub(super) fn is_versioned(&self) -> bool {
        !self.per_version.is_empty()
    }

    /// Version idents the unit declares, in declaration order.
    pub(super) fn versions(&self) -> Vec<String> {
        self.per_version.keys().cloned().collect()
    }

    /// Whether `version` names a version of this unit, by ident or by value.
    pub(super) fn knows_version(&self, version: &str) -> bool {
        let ident = self
            .aliases
            .get(version)
            .map(String::as_str)
            .unwrap_or(version);
        self.per_version.contains_key(ident)
    }

    /// Whether `name` is declared at `version`.
    ///
    /// `version` may be a member ident or its display value.
    pub(super) fn declares(&self, version: Option<&str>, name: &str) -> bool {
        let Some(version) = version else {
            return self
                .unversioned
                .as_ref()
                .is_some_and(|names| names.contains(name));
        };
        let ident = self
            .aliases
            .get(version)
            .map(String::as_str)
            .unwrap_or(version);
        self.per_version
            .get(ident)
            .is_some_and(|names| names.contains(&format!("{ident}::{name}")))
    }

    /// Canonical enum and bitmask members exposed to generator targets.
    pub(super) fn members(&self) -> &BTreeSet<String> {
        &self.members
    }

    fn collect_members(spec: &hir::Specification, members: &mut BTreeSet<String>) {
        hir::DeclarationNames::visit_declarations(&spec.0, "", &mut |name, kind| {
            if kind == hir::DeclarationKind::Member {
                members.insert(name.to_string());
            }
        });
    }

    /// Lowers one unit into the HIR its interface is read from.
    fn lower(
        typed_ast: typed_ast::Specification,
        path: &Path,
        mounts: &BTreeMap<String, PathBuf>,
    ) -> Result<hir::Specification, ImportError> {
        let mut resolver = crate::library::include_resolver(mounts);
        // An export index needs source declarations, before selected constants
        // or array dimensions are evaluated during compilation.
        Pipeline::lower_source_spec(typed_ast, path, &mut *resolver)
            .map_err(|err| Self::error(path, err))
    }

    /// Names the file a failed interface read came from.
    fn error(path: &Path, reason: impl std::fmt::Display) -> ImportError {
        ImportError::Parse {
            path: path.to_path_buf(),
            reason: reason.to_string(),
        }
    }
}
