//! API versioning: one `@version` enum, `@added`/`@removed` lifecycle annotations
//! and per-version HIR projection.
//!
//! Phase 1 is deliberately small. A specification is versioned by marking one
//! enum with `@version`; its members, in declaration order, are the version
//! history. `@added(Versions::v1)` and `@removed(Versions::v2)` mark when a
//! declaration exists; annotation order never matters. Renames are expressed by
//! declaring a new member with a disjoint interval plus `@rename`, exactly like
//! the desugaring `versioned idl -> multi idl` describes.
//!
//! Projection is a pure HIR rewrite: each version is wrapped in
//! `module <version-ident> { ... }`, lifecycle annotations and the version enum
//! are removed, and the document version pragma carries the version value. The
//! merged form keeps one module per selected version so generators can stay
//! version-free.

mod claims;
mod error;
mod lifecycle;
pub mod map;
mod paths;
mod project;
mod timeline;

#[cfg(test)]
mod tests;

pub use crate::hir::VersionDef;
pub use error::VersioningError;
pub(crate) use timeline::VersionSelection;
pub use timeline::{VersionId, VersionTimeline};

use lifecycle::VersionVisitor as _;

use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::error::{ParseError, ParserResult};
use crate::hir::{Definition, ParserProperties, Pragma, Specification, VersionParameter};
/// One versioning error together with its logical declaration path.
pub(crate) struct VersioningDiagnostic {
    pub(crate) location: String,
    pub(crate) error: VersioningError,
}

/// Generation property that selects one API version by member ident or value.
pub const API_VERSION_PROPERTY: &str = "api_version";
/// Generation property that selects several API versions (comma separated, or `*`).
pub const API_VERSIONS_PROPERTY: &str = "api_versions";
/// Generation property that selects the version output layout.
pub const VERSION_LAYOUT_PROPERTY: &str = "version_layout";
/// Generation property that lists the API version modules of a projection.
///
/// The HIR stage sets it for every versioned contract; targets that cannot
/// render module-scoped output yet use it to fail loudly instead of emitting
/// code that does not compile.
pub const API_VERSION_MODULES_PROPERTY: &str = "api_version_modules";
/// Layout value: one specification holding one module per version.
pub const LAYOUT_MERGED: &str = "merged";
/// Layout value: one projection per version.
pub const LAYOUT_PER_VERSION: &str = "per_version";
/// What kind of declaration a [`MemberInterval`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntervalKind {
    /// A struct, exception, union, enum or typedef declaration.
    Type,
    /// A member of a struct, exception or union.
    Member,
    /// A member of the version enum's own timeline is not reported; this
    /// covers enumerators of ordinary enums.
    Enumerator,
    /// A value of a bitmask.
    BitmaskValue,
    /// An interface operation.
    Operation,
    /// One parameter of an operation.
    Parameter,
    /// An interface attribute (expanded into operations for HTTP).
    Attribute,
}

/// The existence interval of one declaration, as half-open timeline indices.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemberInterval {
    /// Declaration path from the specification root, `::`-joined, without
    /// any version module prefix.
    pub path: String,
    /// What the declaration is.
    pub kind: IntervalKind,
    /// First timeline index where the declaration exists (inclusive).
    pub from: usize,
    /// First timeline index where it no longer exists (exclusive).
    pub until: usize,
}

/// Result of analysing the API versioning annotations of a specification.
#[derive(Debug, Clone)]
pub struct VersioningRecord {
    timeline: VersionTimeline,
    parameter: Option<VersionParameter>,
}

impl crate::semantic::Analysis {
    fn project(
        &self,
        record: &VersioningRecord,
        spec: &Specification,
        version: VersionId,
    ) -> ParserResult<Specification> {
        let mut projected = record.project_source(spec, version)?;
        self.run(&mut projected, &crate::semantic::IntegerImports::default())?;
        Ok(projected)
    }

    /// Projects one version using the wire declarations in the unit's import scope.
    pub fn project_unwrapped(
        &self,
        record: &VersioningRecord,
        spec: &Specification,
        version: VersionId,
    ) -> ParserResult<Vec<Definition>> {
        let projected = self.project(record, spec, version)?;
        let mut definitions = Vec::new();
        for definition in projected.0 {
            match definition {
                Definition::Pragma(Pragma::XidlcOpenApiVersion(_)) => {}
                Definition::ModuleDcl(module) => definitions.extend(module.definition),
                definition => definitions.push(definition),
            }
        }
        Ok(definitions)
    }
}

impl VersioningRecord {
    /// Validates every API versioning annotation of a specification.
    ///
    /// Validation always runs, even when no version is projected. Returns
    /// `None` for specifications without a `@version` enum, and fails when
    /// lifecycle annotations appear without one.
    pub fn analyze(spec: &Specification) -> ParserResult<Option<VersioningRecord>> {
        let (record, errors) = Self::analyze_all(spec);
        if let Some(first) = errors.into_iter().next() {
            return Err(first.error.into());
        }
        Ok(record)
    }

    /// Collects all API versioning violations across `spec` into `bag`.
    ///
    /// Returns the discovered [`VersioningRecord`] when a valid `@version`
    /// timeline was constructed, allowing downstream passes to continue
    /// inspecting projected versions even when lifecycle diagnostics occurred.
    pub fn collect_diagnostics(
        spec: &Specification,
        bag: &mut DiagnosticBag,
    ) -> Option<VersioningRecord> {
        let (record, errors) = Self::analyze_all(spec);
        for item in errors {
            bag.push(
                Diagnostic::error(
                    DiagnosticCode::VersioningError,
                    0..0,
                    item.error.to_string(),
                )
                .with_location(item.location),
            );
        }
        record
    }

    fn analyze_all(spec: &Specification) -> (Option<VersioningRecord>, Vec<VersioningDiagnostic>) {
        let (discovery, mut errors) = lifecycle::discover_all(&spec.0);
        let Some((ident, members)) = discovery.version_enum else {
            for (annotation, decl) in discovery.saw_lifecycle {
                errors.push(VersioningDiagnostic {
                    location: decl.clone(),
                    error: VersioningError::MissingVersionEnum { annotation, decl },
                });
            }
            claims::collect_diagnostics(spec, None, &mut errors);
            return (None, errors);
        };
        let timeline = match VersionTimeline::from_members(ident.clone(), &members) {
            Ok(timeline) => timeline,
            Err(error) => {
                errors.push(VersioningDiagnostic {
                    location: ident,
                    error,
                });
                return (None, errors);
            }
        };
        let mut validator = lifecycle::LifecycleCollector {
            timeline: &timeline,
            errors: Vec::new(),
        };
        let _ = validator.walk(&spec.0, "", lifecycle::Availability::full());
        errors.extend(validator.errors);
        claims::collect_diagnostics(spec, Some(&timeline), &mut errors);
        (
            Some(VersioningRecord {
                timeline,
                parameter: discovery.version_parameter,
            }),
            errors,
        )
    }

    /// The wire location and name carried by clients of this version timeline.
    pub fn parameter(&self) -> Option<&VersionParameter> {
        self.parameter.as_ref()
    }

    /// The version history declared by the `@version` enum.
    pub fn timeline(&self) -> &VersionTimeline {
        &self.timeline
    }

    /// The existence interval of every versioned declaration, read from the
    /// unprojected specification. Version modules carry no lifecycle
    /// annotations after projection, so this is the only view the adapter
    /// stage can pair versions from.
    pub fn member_intervals(&self, spec: &Specification) -> ParserResult<Vec<MemberInterval>> {
        lifecycle::collect_intervals(&spec.0, &self.timeline)
    }

    /// Resolves a version member name or display value for a CLI or plugin.
    pub fn resolve_version(&self, raw: &str) -> ParserResult<VersionId> {
        self.timeline.find(raw).map_err(Into::into)
    }

    /// Projects `version` into an ordinary specification.
    pub fn project(&self, spec: &Specification, version: VersionId) -> ParserResult<Specification> {
        crate::semantic::Analysis::default().project(self, spec, version)
    }

    /// Projects declarations for `version` without the artifact wrapper.
    ///
    /// The returned definitions omit the outer version module and the
    /// `XidlcOpenApiVersion` pragma while retaining other top-level pragmas.
    pub fn project_unwrapped(
        &self,
        spec: &Specification,
        version: VersionId,
    ) -> ParserResult<Vec<Definition>> {
        crate::semantic::Analysis::default().project_unwrapped(self, spec, version)
    }

    /// Projects source declarations before evaluating constants or array sizes.
    pub fn project_source(
        &self,
        spec: &Specification,
        version: VersionId,
    ) -> ParserResult<Specification> {
        project::project_version(spec, &self.timeline, version)
    }

    /// Projects every selected version into one specification with one module
    /// per version, in timeline order.
    pub fn merge(
        &self,
        spec: &Specification,
        versions: &[VersionId],
    ) -> ParserResult<Specification> {
        let mut merged = self.merge_source(spec, versions)?;
        crate::semantic::Analysis::default()
            .run(&mut merged, &crate::semantic::IntegerImports::default())?;
        Ok(merged)
    }

    /// Merges selected source contracts before their shared semantic analysis.
    pub fn merge_source(
        &self,
        spec: &Specification,
        versions: &[VersionId],
    ) -> ParserResult<Specification> {
        project::merge_versions(spec, &self.timeline, versions)
    }
}

/// How versioned output is laid out for the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VersionLayout {
    /// One specification with one module per selected version.
    Merged,
    /// One projection per selected version.
    PerVersion,
}

impl VersionLayout {
    /// Reads [`VERSION_LAYOUT_PROPERTY`] from generation properties.
    pub(crate) fn from_properties(properties: &ParserProperties) -> ParserResult<Self> {
        let Some(value) = properties
            .get(VERSION_LAYOUT_PROPERTY)
            .and_then(serde_json::Value::as_str)
        else {
            return Ok(Self::Merged);
        };
        match value {
            LAYOUT_MERGED => Ok(Self::Merged),
            LAYOUT_PER_VERSION => Ok(Self::PerVersion),
            other => Err(VersioningError::UnknownVersionLayout {
                value: other.to_string(),
            }
            .into()),
        }
    }
}

/// Reads the requested version selection from generation properties.
///
/// A selection property on a specification without a `@version` enum is an
/// error, so build flags cannot silently do nothing.
pub(crate) fn selection_from_properties(
    properties: &ParserProperties,
) -> ParserResult<Option<VersionSelection>> {
    VersionSelection::from_properties(properties)
}

/// Resolves the requested versions, defaulting to every declared version.
pub(crate) fn selected_versions(
    selection: Option<&VersionSelection>,
    record: &VersioningRecord,
) -> ParserResult<Vec<VersionId>> {
    match selection {
        Some(selection) => selection.resolve(&record.timeline),
        None => Ok(record.timeline.iter().map(|(id, _)| id).collect()),
    }
}

/// Reports a selection requested for an unversioned specification.
pub(crate) fn unversioned_selection_error(selection: &VersionSelection) -> ParseError {
    VersioningError::UnversionedSpecification {
        selection: selection.describe(),
    }
    .into()
}
