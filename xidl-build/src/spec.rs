//! Generation request shared by the CLI and bundled compiler backends.

use crate::error::Error;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Generator languages whose CLI form accepts `--client`, `--server`, and
/// `--mock` flags.
pub(crate) const CLIENT_SERVER_LANGS: [&str; 7] = [
    "rust",
    "rust-jsonrpc",
    "rust-axum",
    "typescript",
    "typescript-rest",
    "go",
    "go-rest",
];

/// The generation request assembled by [`Builder`](crate::Builder) and executed
/// by one backend.
pub(crate) struct GenerateSpec {
    pub(crate) lang: String,
    pub(crate) out_dir: PathBuf,
    pub(crate) client: bool,
    pub(crate) server: bool,
    pub(crate) mock: bool,
    pub(crate) api_version: Option<String>,
    pub(crate) api_versions: Option<String>,
    pub(crate) target_options: BTreeMap<String, String>,
    pub(crate) inputs: Vec<PathBuf>,
}

impl GenerateSpec {
    /// Reads one target-specific generator option by key.
    pub(crate) fn option(&self, key: &str) -> Option<&str> {
        self.target_options.get(key).map(String::as_str)
    }

    /// Whether the selected generator has client/server side switches.
    pub(crate) fn has_client_server_sides(&self) -> bool {
        CLIENT_SERVER_LANGS.contains(&self.lang.as_str())
    }

    /// Enforces the shared request contract across CLI and bundled backends.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        let client_server_lang = self.has_client_server_sides();
        if client_server_lang && !self.client && !self.server {
            return Err(Error::Config(format!(
                "the '{}' generator cannot express client=false and server=false; \
                 enable at least one side",
                self.lang
            )));
        }
        if !client_server_lang && self.mock {
            return Err(Error::Config(format!(
                "xidlc CLI does not accept --mock for the '{}' generator",
                self.lang
            )));
        }
        if self.option("openapi_version").is_some() && self.lang != "openapi" {
            return Err(Error::Config(format!(
                "xidlc CLI only accepts --version for the 'openapi' generator, not \
                 the '{}' generator",
                self.lang
            )));
        }
        Ok(())
    }
}
