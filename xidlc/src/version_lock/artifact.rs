//! Pluggable generated-artifact fingerprinting for frozen API versions.

use super::LockedVersion;
use super::openapi::OpenApiFingerprints;
use crate::error::IdlcResult;
use crate::library::ResolvedInputs;
use crate::units::UnitGraph;

/// Optional generated artifact to fingerprint alongside the IDL projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum VersionArtifact {
    /// The OpenAPI document and the schemas reachable from its operations.
    OpenApi,
}

/// Computes deterministic fingerprints for one generated artifact family.
pub(super) trait ArtifactFingerprinter {
    /// Hashes the generated artifact for one API version value.
    fn fingerprint(&mut self, version: &str) -> IdlcResult<String>;
}

impl VersionArtifact {
    /// Constructs a fingerprinter bound to the loaded unit graph and inputs.
    pub(super) fn fingerprinter<'a>(
        self,
        graph: &'a UnitGraph,
        resolved: &ResolvedInputs,
    ) -> IdlcResult<Box<dyn ArtifactFingerprinter + 'a>> {
        match self {
            Self::OpenApi => Ok(Box::new(OpenApiFingerprints::new(graph, resolved)?)),
        }
    }

    /// Returns the recorded artifact family stored on `entry`, if any.
    pub(super) fn recorded_in(entry: &LockedVersion) -> Option<Self> {
        entry.openapi_fingerprint.as_ref().map(|_| Self::OpenApi)
    }

    /// Stores `digest` into the lock-entry field owned by this artifact family.
    pub(super) fn store_fingerprint(self, entry: &mut LockedVersion, digest: String) {
        match self {
            Self::OpenApi => entry.openapi_fingerprint = Some(digest),
        }
    }
}
