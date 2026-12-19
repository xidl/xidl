//! Generation request shared by the CLI and bundled compiler backends.

use crate::error::Error;
use std::path::PathBuf;

/// Generator languages whose CLI form accepts `--client`, `--server`, and
/// `--mock` flags.
pub(crate) const CLIENT_SERVER_LANGS: [&str; 9] = [
    "rust",
    "rust-jsonrpc",
    "rust-axum",
    "rust-axum-adapters",
    "typescript",
    "typescript-rest",
    "typescript-rest-adapters",
    "go",
    "go-rest",
];

/// A document generator has one target-specific option.
#[derive(Clone, Debug)]
pub(crate) enum DocumentOption {
    OpenApiVersion(String),
    JsonSchemaId(String),
}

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
    pub(crate) document: Option<DocumentOption>,
    pub(crate) inputs: Vec<PathBuf>,
}

impl GenerateSpec {
    /// Whether the selected generator has client/server side switches.
    pub(crate) fn has_client_server_sides(&self) -> bool {
        CLIENT_SERVER_LANGS.contains(&self.lang.as_str())
    }

    /// Checks target options before invoking either compiler backend.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.has_client_server_sides() && !self.client && !self.server {
            return Err(Error::Config(format!(
                "the '{}' generator cannot express client=false and server=false; \
                 enable at least one side",
                self.lang
            )));
        }
        match (&self.document, self.lang.as_str()) {
            (None, _)
            | (Some(DocumentOption::OpenApiVersion(_)), "openapi")
            | (Some(DocumentOption::JsonSchemaId(_)), "json-schema" | "json_schema") => Ok(()),
            (Some(DocumentOption::OpenApiVersion(_)), lang) => Err(Error::Config(format!(
                "xidlc CLI only accepts --version for the 'openapi' generator, not the '{lang}' generator"
            ))),
            (Some(DocumentOption::JsonSchemaId(_)), _) => Err(Error::Config(
                "--id requires the json-schema generator".into(),
            )),
        }
    }
}
