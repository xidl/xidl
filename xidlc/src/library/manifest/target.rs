use super::ManifestError;
use crate::targets::Plugin;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// One `[[generate]]` target entry after validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateTarget {
    target: String,
    out_dir: String,
    client: Option<bool>,
    server: Option<bool>,
    mock: bool,
    api_version: Option<String>,
    api_versions: Option<String>,
    options: BTreeMap<String, String>,
}

impl GenerateTarget {
    /// Declared target name, alias, or external plugin key.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// Declared output directory path.
    pub fn out_dir(&self) -> &str {
        &self.out_dir
    }

    /// Explicit client generation toggle, if declared.
    pub fn client(&self) -> Option<bool> {
        self.client
    }

    /// Explicit server generation toggle, if declared.
    pub fn server(&self) -> Option<bool> {
        self.server
    }

    /// Resolves `(client, server)` flags using target defaults when both are omitted.
    pub fn resolved_client_server(&self) -> (bool, bool) {
        if self.client.is_none() && self.server.is_none() {
            Plugin::from_name(&self.target).default_client_server()
        } else {
            (self.client.unwrap_or(false), self.server.unwrap_or(false))
        }
    }

    /// Whether mock generation is enabled for this target.
    pub fn mock(&self) -> bool {
        self.mock
    }

    /// Single API version selector for versioned contracts, if declared.
    pub fn api_version(&self) -> Option<&str> {
        self.api_version.as_deref()
    }

    /// Multi-version selector (`v1,v2` or `*`) for versioned contracts, if declared.
    pub fn api_versions(&self) -> Option<&str> {
        self.api_versions.as_deref()
    }

    /// Target-specific string options forwarded into generator properties.
    pub fn options(&self) -> &BTreeMap<String, String> {
        &self.options
    }

    /// Validates one raw `[[generate]]` entry into a [`GenerateTarget`].
    pub(super) fn parse(
        manifest: &Path,
        index: usize,
        raw: RawGenerateTarget,
    ) -> Result<Self, ManifestError> {
        let site = TargetParseSite {
            manifest,
            field: format!("generate[{index}]"),
        };
        let target = site.required_trimmed("target", raw.target)?;
        let out_dir = site.required_trimmed("out_dir", raw.out_dir)?;
        if raw.api_version.is_some() && raw.api_versions.is_some() {
            return Err(
                site.invalid("declares both `api_version` and `api_versions`; keep exactly one")
            );
        }
        let api_version = site.optional_trimmed("api_version", raw.api_version)?;
        let api_versions = site.optional_trimmed("api_versions", raw.api_versions)?;
        let options = site.validate_options(raw.options)?;

        Ok(Self {
            target,
            out_dir,
            client: raw.client,
            server: raw.server,
            mock: raw.mock,
            api_version,
            api_versions,
            options,
        })
    }
}

/// Manifest location and field prefix shared by one `[[generate]]` entry.
struct TargetParseSite<'a> {
    manifest: &'a Path,
    field: String,
}

impl TargetParseSite<'_> {
    /// Trims a required string field and rejects blank values.
    fn required_trimmed(&self, name: &str, value: String) -> Result<String, ManifestError> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(self.invalid_field(&format!("{}.{name}", self.field), "must not be empty"));
        }
        Ok(trimmed.to_string())
    }

    /// Trims an optional string field and rejects blank values when present.
    fn optional_trimmed(
        &self,
        name: &str,
        value: Option<String>,
    ) -> Result<Option<String>, ManifestError> {
        value
            .map(|inner| self.required_trimmed(name, inner))
            .transpose()
    }

    /// Rejects option tables containing blank keys.
    fn validate_options(
        &self,
        options: BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, ManifestError> {
        for key in options.keys() {
            if key.trim().is_empty() {
                return Err(self.invalid_field(
                    &format!("{}.options", self.field),
                    "option key must not be empty",
                ));
            }
        }
        Ok(options)
    }

    /// Builds a [`ManifestError::InvalidField`] for this `[[generate]]` entry.
    fn invalid(&self, reason: impl Into<String>) -> ManifestError {
        self.invalid_field(&self.field, reason)
    }

    /// Builds a [`ManifestError::InvalidField`] for `field`.
    fn invalid_field(&self, field: &str, reason: impl Into<String>) -> ManifestError {
        ManifestError::InvalidField {
            path: self.manifest.to_path_buf(),
            field: field.to_string(),
            reason: reason.into(),
        }
    }
}

/// One `[[generate]]` table as it appears on disk, before validation.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawGenerateTarget {
    target: String,
    out_dir: String,
    #[serde(default)]
    client: Option<bool>,
    #[serde(default)]
    server: Option<bool>,
    #[serde(default)]
    mock: bool,
    #[serde(default)]
    api_version: Option<String>,
    #[serde(default)]
    api_versions: Option<String>,
    #[serde(default)]
    options: BTreeMap<String, String>,
}
