//! Shared GitHub release listing and asset download helpers for toolchains and plugins.

use super::command::{CommandRunner, argument};
use super::error::LibraryError;
use std::fmt;
use std::path::Path;

/// Errors returned while listing GitHub release tags.
#[derive(Debug)]
pub(crate) enum ReleaseListError {
    /// Fetching the GitHub releases endpoint failed.
    Fetch(LibraryError),
    /// Decoding the GitHub releases JSON payload failed.
    Parse(serde_json::Error),
}

impl fmt::Display for ReleaseListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(err) => write!(f, "cannot list releases: {err}"),
            Self::Parse(err) => write!(f, "cannot read the release listing: {err}"),
        }
    }
}

impl std::error::Error for ReleaseListError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Fetch(err) => Some(err),
            Self::Parse(err) => Some(err),
        }
    }
}

/// Default public GitHub web host.
pub(crate) const DEFAULT_GITHUB_BASE_URL: &str = "https://github.com";

/// Default public GitHub REST API host.
pub(crate) const DEFAULT_GITHUB_API_URL: &str = "https://api.github.com";

/// Minimal GitHub release JSON payload containing only the release tag name.
#[derive(serde::Deserialize)]
struct ReleasePayload {
    tag_name: String,
}

/// Minimal GitHub release asset payload containing only the asset file name.
#[derive(serde::Deserialize)]
struct ReleaseAssetPayload {
    name: String,
}

/// Minimal GitHub single-release payload containing only its published assets.
#[derive(serde::Deserialize)]
struct ReleaseAssetsPayload {
    #[serde(default)]
    assets: Vec<ReleaseAssetPayload>,
}

/// Client for listing and downloading GitHub release assets via `curl`.
pub(crate) struct GithubReleases {
    base_url: String,
    api_url: String,
}

impl GithubReleases {
    /// Creates a client targeting the public GitHub web and API endpoints.
    pub(crate) fn new() -> Self {
        Self::with_endpoints(
            DEFAULT_GITHUB_BASE_URL.to_string(),
            DEFAULT_GITHUB_API_URL.to_string(),
        )
    }

    /// Creates a client targeting custom `base_url` and `api_url` hosts.
    pub(crate) fn with_endpoints(base_url: String, api_url: String) -> Self {
        Self { base_url, api_url }
    }

    /// Returns the web host trimmed of trailing slashes.
    pub(crate) fn base_url(&self) -> &str {
        self.base_url.trim_end_matches('/')
    }

    /// Builds the download URL for `asset` in `repository` at release `tag`.
    pub(crate) fn asset_url(&self, repository: &str, tag: &str, asset: &str) -> String {
        format!(
            "{}/{repository}/releases/download/{tag}/{asset}",
            self.base_url()
        )
    }

    /// Lists release tags published by `repository`.
    pub(crate) fn release_tags(&self, repository: &str) -> Result<Vec<String>, ReleaseListError> {
        let url = format!(
            "{}/repos/{repository}/releases?per_page=100",
            self.api_url.trim_end_matches('/')
        );
        let body = self.get_json(&url).map_err(ReleaseListError::Fetch)?;
        let payload: Vec<ReleasePayload> =
            serde_json::from_str(&body).map_err(ReleaseListError::Parse)?;
        Ok(payload
            .into_iter()
            .map(|release| release.tag_name)
            .collect())
    }

    /// Lists asset file names published on `repository` release `tag`.
    pub(crate) fn release_assets(
        &self,
        repository: &str,
        tag: &str,
    ) -> Result<Vec<String>, ReleaseListError> {
        let url = format!(
            "{}/repos/{repository}/releases/tags/{tag}",
            self.api_url.trim_end_matches('/')
        );
        let body = self.get_json(&url).map_err(ReleaseListError::Fetch)?;
        let payload: ReleaseAssetsPayload =
            serde_json::from_str(&body).map_err(ReleaseListError::Parse)?;
        Ok(payload.assets.into_iter().map(|asset| asset.name).collect())
    }

    /// Sends a GitHub REST API GET request and returns the UTF-8 response body.
    fn get_json(&self, url: &str) -> Result<String, LibraryError> {
        CommandRunner::output(
            "curl",
            &[
                "-fsSL".to_string(),
                "-H".to_string(),
                "Accept: application/vnd.github+json".to_string(),
                url.to_string(),
            ],
        )
    }

    /// Downloads the raw bytes at `url`.
    pub(crate) fn download_bytes(&self, url: &str) -> Result<Vec<u8>, LibraryError> {
        CommandRunner::bytes("curl", &["-fsSL".to_string(), url.to_string()])
    }

    /// Downloads UTF-8 text at `url`.
    pub(crate) fn download_text(&self, url: &str) -> Result<String, LibraryError> {
        CommandRunner::output("curl", &["-fsSL".to_string(), url.to_string()])
    }

    /// Downloads `url` directly into `destination`.
    pub(crate) fn download_to_file(
        &self,
        url: &str,
        destination: &Path,
    ) -> Result<(), LibraryError> {
        CommandRunner::run(
            "curl",
            &[
                "-fsSL".to_string(),
                "-o".to_string(),
                argument(destination),
                url.to_string(),
            ],
        )
    }
}
