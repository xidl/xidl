use crate::library::command::CommandRunner;
use crate::library::error::LibraryError;
use crate::library::manifest::PluginRepo;

/// Archive bytes and the `.sha256` sidecar for one plugin release.
pub struct PluginArchive {
    bytes: Vec<u8>,
    checksum: String,
}

impl PluginArchive {
    /// Archive payload and its checksum sidecar text.
    pub fn new(bytes: Vec<u8>, checksum: impl Into<String>) -> Self {
        Self {
            bytes,
            checksum: checksum.into(),
        }
    }

    /// Downloaded archive bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// `.sha256` sidecar text, before parsing.
    pub fn checksum(&self) -> &str {
        &self.checksum
    }
}

/// One release asset the cache wants to download.
pub struct PluginDownload {
    repo: PluginRepo,
    tag: String,
    archive: String,
    plugin: String,
}

impl PluginDownload {
    /// Builds a download request for one release asset.
    pub(crate) fn new(repo: PluginRepo, tag: String, archive: String, plugin: String) -> Self {
        Self {
            repo,
            tag,
            archive,
            plugin,
        }
    }

    /// Repository that published the release.
    pub fn repo(&self) -> &PluginRepo {
        &self.repo
    }

    /// Release tag, such as `v0.3.0`.
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Asset file name, such as `xidl-http-docs-aarch64-apple-darwin.tar.gz`.
    pub fn archive(&self) -> &str {
        &self.archive
    }

    /// `[plugins]` key this download satisfies.
    pub fn plugin(&self) -> &str {
        &self.plugin
    }
}

/// Source of released plugin binaries.
///
/// Unit tests supply a fake implementation so resolution, checksum checks, and
/// archive extraction run without a network.
pub trait PluginSource: Send + Sync {
    /// Release tags published by `repo`, such as `v0.3.0`.
    fn release_tags(&self, repo: &PluginRepo) -> Result<Vec<String>, LibraryError>;

    /// Archive and `.sha256` sidecar for `request`.
    fn fetch(&self, request: &PluginDownload) -> Result<PluginArchive, LibraryError>;
}

/// Reads plugin release assets from GitHub.
pub struct GithubPluginSource {
    base_url: String,
    api_url: String,
}

impl GithubPluginSource {
    /// Source that uses the public GitHub host.
    pub fn new() -> Self {
        Self::with_endpoints(
            "https://github.com".to_string(),
            "https://api.github.com".to_string(),
        )
    }

    /// Source whose release and API hosts are `base_url` and `api_url`.
    pub fn with_endpoints(base_url: String, api_url: String) -> Self {
        Self { base_url, api_url }
    }

    /// Download URL of one release asset.
    fn asset_url(&self, request: &PluginDownload) -> String {
        format!(
            "{}/{}/{}/releases/download/{}/{}",
            self.base_url.trim_end_matches('/'),
            request.repo.owner(),
            request.repo.repo(),
            request.tag,
            request.archive
        )
    }

    /// Candidate `.sha256` sidecar URLs for `request`, preferred convention first.
    ///
    /// `xidl-community` releases publish `<bin>-<triple>.sha256` alongside the
    /// archive, while some third-party releases append `.sha256` directly to
    /// the archive file name.
    pub(crate) fn checksum_urls(&self, request: &PluginDownload) -> Vec<String> {
        let base = format!(
            "{}/{}/{}/releases/download/{}",
            self.base_url.trim_end_matches('/'),
            request.repo.owner(),
            request.repo.repo(),
            request.tag
        );
        let archive = request.archive();
        let stem = archive
            .strip_suffix(".tar.gz")
            .or_else(|| archive.strip_suffix(".zip"));
        let mut urls = Vec::with_capacity(2);
        if let Some(stem) = stem {
            urls.push(format!("{base}/{stem}.sha256"));
        }
        urls.push(format!("{base}/{archive}.sha256"));
        urls
    }
}

impl Default for GithubPluginSource {
    fn default() -> Self {
        Self::new()
    }
}

/// The only part of a release payload this source reads.
#[derive(serde::Deserialize)]
struct ReleasePayload {
    tag_name: String,
}

impl PluginSource for GithubPluginSource {
    fn release_tags(&self, repo: &PluginRepo) -> Result<Vec<String>, LibraryError> {
        let url = format!(
            "{}/repos/{}/{}/releases?per_page=100",
            self.api_url.trim_end_matches('/'),
            repo.owner(),
            repo.repo()
        );
        let body = CommandRunner::output(
            "curl",
            &[
                "-fsSL".to_string(),
                "-H".to_string(),
                "Accept: application/vnd.github+json".to_string(),
                url,
            ],
        )
        .map_err(|err| {
            LibraryError::plugin(&repo.slug(), format!("cannot list releases: {err}"))
        })?;
        let payload: Vec<ReleasePayload> = serde_json::from_str(&body).map_err(|err| {
            LibraryError::plugin(
                &repo.slug(),
                format!("cannot read the release listing: {err}"),
            )
        })?;
        Ok(payload
            .into_iter()
            .map(|release| release.tag_name)
            .collect())
    }

    fn fetch(&self, request: &PluginDownload) -> Result<PluginArchive, LibraryError> {
        let url = self.asset_url(request);
        let bytes =
            CommandRunner::bytes("curl", &["-fsSL".to_string(), url.clone()]).map_err(|err| {
                LibraryError::plugin(request.plugin(), format!("cannot download `{url}`: {err}"))
            })?;
        let checksum_urls = self.checksum_urls(request);
        let mut last_error = None;
        for checksum_url in &checksum_urls {
            match CommandRunner::output("curl", &["-fsSL".to_string(), checksum_url.clone()]) {
                Ok(checksum) => return Ok(PluginArchive::new(bytes, checksum)),
                Err(err) => last_error = Some((checksum_url, err)),
            }
        }
        let reason = match last_error {
            Some((checksum_url, err)) => {
                format!("cannot download checksum `{checksum_url}`: {err}")
            }
            None => format!("no checksum URL available for `{url}`"),
        };
        Err(LibraryError::plugin(request.plugin(), reason))
    }
}
