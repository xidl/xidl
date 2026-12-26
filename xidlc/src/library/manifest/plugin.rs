use super::ManifestError;
use semver::{Version, VersionReq};
use serde::Deserialize;
use std::path::Path;

/// GitHub repository that publishes community plugin binaries.
pub const COMMUNITY_REPOSITORY: &str = "xidl/xidl-community";

/// How a community plugin selects a `xidl/xidl-community` release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginPin {
    /// Exact release tag `v<version>`, resolved without listing releases.
    Exact(Version),
    /// Highest published tag that satisfies the requirement.
    Requirement(VersionReq),
}

/// `github.com/<owner>/<repo>` coordinates of a plugin release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRepo {
    host: String,
    owner: String,
    repo: String,
}

impl PluginRepo {
    /// Repository that publishes community plugins.
    pub fn community() -> Self {
        Self {
            host: "github.com".to_string(),
            owner: "xidl".to_string(),
            repo: "xidl-community".to_string(),
        }
    }

    /// Host segment of the cache path, such as `github.com`.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Repository owner, such as `xidl`.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// Repository name, such as `xidl-community`.
    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// `owner/repo` path used in GitHub release URLs.
    pub fn slug(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    /// Canonical `host/owner/repo` coordinate recorded in `xidl.lock`.
    pub fn canonical(&self) -> String {
        format!("{}/{}/{}", self.host, self.owner, self.repo)
    }
}

/// One `[plugins]` entry after validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginSpec {
    /// `community/<bin>@<version>` release from [`COMMUNITY_REPOSITORY`].
    Community {
        /// Executable name inside the release archive.
        bin: String,
        /// Exact version or semantic version requirement.
        pin: PluginPin,
    },
    /// Third-party GitHub release pinned to a tag.
    Github {
        /// Parsed `github.com/owner/repo` source.
        repo: PluginRepo,
        /// Release tag, such as `v1.0.0`.
        tag: String,
        /// Executable name inside the release archive.
        bin: String,
    },
    /// Local executable, relative to the manifest directory.
    Path {
        /// Path as written in the manifest.
        path: String,
    },
}

impl PluginSpec {
    /// Executable name this entry installs or runs.
    pub fn bin(&self) -> Option<&str> {
        match self {
            Self::Community { bin, .. } | Self::Github { bin, .. } => Some(bin),
            Self::Path { .. } => None,
        }
    }

    /// Local path, when this entry does not download a release.
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Path { path } => Some(path),
            Self::Community { .. } | Self::Github { .. } => None,
        }
    }

    /// Community version pin, when this entry uses the shorthand.
    pub fn pin(&self) -> Option<&PluginPin> {
        match self {
            Self::Community { pin, .. } => Some(pin),
            Self::Github { .. } | Self::Path { .. } => None,
        }
    }

    /// GitHub coordinates, when this entry downloads a third-party release.
    pub fn repo(&self) -> Option<&PluginRepo> {
        match self {
            Self::Github { repo, .. } => Some(repo),
            Self::Community { .. } | Self::Path { .. } => None,
        }
    }

    /// Release tag, when this entry pins one directly.
    pub fn tag(&self) -> Option<&str> {
        match self {
            Self::Github { tag, .. } => Some(tag),
            Self::Community { .. } | Self::Path { .. } => None,
        }
    }

    /// Validates one `[plugins]` entry.
    pub(super) fn parse(manifest: &Path, key: &str, raw: RawPlugin) -> Result<Self, ManifestError> {
        let site = ParseSite {
            manifest,
            key,
            field: format!("plugins.{key}"),
        };
        site.validate_key()?;
        match raw {
            RawPlugin::Shorthand(value) => site.shorthand(&value),
            RawPlugin::Table(table) => site.table(table),
        }
    }

    /// Reports whether `name` is empty, blank, or a path segment.
    pub(crate) fn unsafe_name(name: &str) -> bool {
        name.trim().is_empty()
            || name != name.trim()
            || name.contains('/')
            || name.contains('\\')
            || name.contains("..")
            || name.contains(char::is_whitespace)
    }
}

/// The manifest location and dotted field shared by one plugin entry.
struct ParseSite<'a> {
    manifest: &'a Path,
    key: &'a str,
    field: String,
}

impl ParseSite<'_> {
    /// Rejects blank keys and keys that name a built-in target or alias.
    fn validate_key(&self) -> Result<(), ManifestError> {
        if self.key.trim().is_empty() {
            return Err(self.invalid("must not be empty"));
        }
        if crate::targets::Plugin::from(self.key).is_builtin() {
            return Err(self.invalid(format!("`{}` shadows a built-in compiler target", self.key)));
        }
        Ok(())
    }

    /// Parses `community/<bin>@<version>`.
    fn shorthand(&self, value: &str) -> Result<PluginSpec, ManifestError> {
        let value = value.trim();
        let Some(rest) = value.strip_prefix("community/") else {
            return Err(self.invalid(format!("`{value}` must start with `community/`")));
        };
        let Some((bin, version)) = rest.split_once('@') else {
            return Err(self.invalid(format!("`{value}` is missing `@<version>`")));
        };
        if version.is_empty() {
            return Err(self.invalid(format!("`{value}` is missing `@<version>`")));
        }
        let bin = self.binary_name(&self.field, bin)?;
        let pin = self.pin(version)?;
        Ok(PluginSpec::Community { bin, pin })
    }

    /// Parses a table entry: GitHub release or local path.
    fn table(&self, table: RawPluginTable) -> Result<PluginSpec, ManifestError> {
        match (table.src, table.path) {
            (Some(_), Some(_)) => {
                Err(self.invalid("declares both `src` and `path`; keep exactly one"))
            }
            (Some(src), None) => self.github(&src, table.tag, table.bin),
            (None, Some(path)) => self.path(&path, table.tag.is_some() || table.bin.is_some()),
            (None, None) => Err(self.invalid("needs exactly one of `src` or `path`")),
        }
    }

    /// Parses `{ src, tag, bin? }`.
    fn github(
        &self,
        src: &str,
        tag: Option<String>,
        bin: Option<String>,
    ) -> Result<PluginSpec, ManifestError> {
        self.required(&format!("{}.src", self.field), src)?;
        let repo = PluginRepo::parse(self, src)?;
        let Some(tag) = tag else {
            return Err(self.invalid("needs `tag` to pin a GitHub release"));
        };
        self.required(&format!("{}.tag", self.field), &tag)?;
        self.release_tag(&format!("{}.tag", self.field), &tag)?;
        let bin = match bin {
            Some(bin) => self.binary_name(&format!("{}.bin", self.field), &bin)?,
            None => self.binary_name(&self.field, &format!("xidl-{}", self.key))?,
        };
        Ok(PluginSpec::Github { repo, tag, bin })
    }

    /// Parses `{ path }`, rejecting revision fields.
    fn path(&self, path: &str, has_release_fields: bool) -> Result<PluginSpec, ManifestError> {
        self.required(&format!("{}.path", self.field), path)?;
        if has_release_fields {
            return Err(self.invalid("`path` plugins cannot declare `tag` or `bin`"));
        }
        Ok(PluginSpec::Path {
            path: path.to_string(),
        })
    }

    /// Parses an exact [`Version`] before a [`VersionReq`].
    ///
    /// `0.3.0` is both shapes. The exact version wins so the resolver can fetch
    /// `v0.3.0` without listing GitHub releases.
    fn pin(&self, value: &str) -> Result<PluginPin, ManifestError> {
        if let Ok(version) = Version::parse(value) {
            return Ok(PluginPin::Exact(version));
        }
        match VersionReq::parse(value) {
            Ok(requirement) => Ok(PluginPin::Requirement(requirement)),
            Err(err) => Err(self.invalid(format!(
                "`{value}` is not a semantic version or version requirement: {err}"
            ))),
        }
    }

    /// Rejects empty binary names and names that escape the cache directory.
    fn binary_name(&self, field: &str, bin: &str) -> Result<String, ManifestError> {
        if PluginSpec::unsafe_name(bin) {
            return Err(self.invalid_field(
                field,
                format!("binary name `{bin}` must not be empty or contain path separators or `..`"),
            ));
        }
        Ok(bin.to_string())
    }

    /// Rejects tags that would escape `<tag>/` in the plugin cache.
    fn release_tag(&self, field: &str, tag: &str) -> Result<(), ManifestError> {
        if PluginSpec::unsafe_name(tag) {
            return Err(self.invalid_field(
                field,
                format!("tag `{tag}` must not be empty or contain path separators or `..`"),
            ));
        }
        Ok(())
    }

    /// Rejects a blank required string.
    fn required(&self, field: &str, value: &str) -> Result<(), ManifestError> {
        if value.trim().is_empty() {
            return Err(self.invalid_field(field, "must not be empty"));
        }
        Ok(())
    }

    /// Builds an [`ManifestError::InvalidField`] for this entry.
    fn invalid(&self, reason: impl Into<String>) -> ManifestError {
        self.invalid_field(&self.field, reason)
    }

    /// Builds an [`ManifestError::InvalidField`] for `field`.
    fn invalid_field(&self, field: &str, reason: impl Into<String>) -> ManifestError {
        ManifestError::InvalidField {
            path: self.manifest.to_path_buf(),
            field: field.to_string(),
            reason: reason.into(),
        }
    }
}

impl PluginRepo {
    /// Parses `github.com/owner/repo` or `https://github.com/owner/repo`.
    fn parse(site: &ParseSite<'_>, src: &str) -> Result<Self, ManifestError> {
        let trimmed = src.trim().trim_end_matches('/');
        let body = trimmed.strip_prefix("https://").unwrap_or(trimmed);
        if body.contains("://") {
            return Err(site.invalid(format!(
                "`{src}` must be `github.com/owner/repo` or `https://github.com/owner/repo`"
            )));
        }
        let body = body.strip_suffix(".git").unwrap_or(body);
        let parts = body
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        if parts.len() != 3 || parts[0] != "github.com" {
            return Err(site.invalid(format!(
                "`{src}` must be `github.com/owner/repo` with no extra path"
            )));
        }
        if parts[1..].iter().any(|part| PluginSpec::unsafe_name(part)) {
            return Err(site.invalid(format!(
                "`{src}` has an empty owner or repo, or a path segment"
            )));
        }
        Ok(Self {
            host: parts[0].to_string(),
            owner: parts[1].to_string(),
            repo: parts[2].to_string(),
        })
    }
}

/// One `[plugins]` value before validation.
#[derive(Debug)]
pub(super) enum RawPlugin {
    /// `community/<bin>@<version>`.
    Shorthand(String),
    /// GitHub release or local path table.
    Table(RawPluginTable),
}

impl<'de> Deserialize<'de> for RawPlugin {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = toml::Value::deserialize(deserializer)?;
        match value {
            toml::Value::String(text) => Ok(Self::Shorthand(text)),
            other => RawPluginTable::deserialize(other)
                .map(Self::Table)
                .map_err(serde::de::Error::custom),
        }
    }
}

/// Table form of a `[plugins]` entry before validation.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawPluginTable {
    /// GitHub repository source.
    #[serde(default)]
    src: Option<String>,
    /// Release tag.
    #[serde(default)]
    tag: Option<String>,
    /// Executable name inside the archive.
    #[serde(default)]
    bin: Option<String>,
    /// Local executable path.
    #[serde(default)]
    path: Option<String>,
}
