//! Builder API that assembles and runs IDL generation for Cargo build scripts.

use crate::error::Error;
use crate::output::{OutputDocument, StagedOutput};
use crate::spec::{GenerateSpec, OPENAPI_VERSION_OPTION};
use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

#[cfg(feature = "bundle")]
use crate::bundle::BundleBackend;

#[cfg(not(feature = "bundle"))]
use crate::cli::CliBackend;

/// Configures and runs IDL code generation from a Cargo build script.
///
/// `Builder` provides a small fluent interface around the `xidlc` compiler.
/// The default configuration targets Rust output, writes into `OUT_DIR`, and
/// enables both client and server generation.
///
/// # Example
///
/// ```no_run
/// fn main() -> Result<(), xidl_build::Error> {
///     xidl_build::Builder::new()
///         .with_lang("openapi")
///         .with_output_filename("api.json")
///         .compile(&["idl/petstore.idl"])?;
///
///     Ok(())
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Builder {
    lang: String,
    out_dir: Option<PathBuf>,
    output_filename: Option<PathBuf>,
    client: bool,
    server: bool,
    mock: bool,
    api_version: Option<String>,
    api_versions: Option<String>,
    target_options: BTreeMap<String, String>,
}

impl Default for Builder {
    fn default() -> Self {
        Self {
            lang: "rust".to_string(),
            out_dir: None,
            output_filename: None,
            client: true,
            server: true,
            mock: false,
            api_version: None,
            api_versions: None,
            target_options: BTreeMap::new(),
        }
    }
}

impl Builder {
    /// Creates a builder with the default configuration.
    ///
    /// Defaults:
    /// - language: `rust`
    /// - output directory: Cargo `OUT_DIR`
    /// - client generation: enabled
    /// - server generation: enabled
    /// - mock generation: disabled
    pub fn new() -> Self {
        Self::default()
    }

    /// Selects the target generator language.
    ///
    /// Built-in target names and aliases match `xidlc`, such as `rust` (`rs`),
    /// `rust-axum` (`axum`), `openapi`, `openrpc` (`open-rpc`), and `mcp`.
    pub fn with_lang(mut self, lang: impl Into<String>) -> Self {
        self.lang = lang.into();
        self
    }

    /// Overrides the output directory used by the generator.
    ///
    /// When not set, [`compile`](Self::compile) reads Cargo's `OUT_DIR`
    /// environment variable.
    pub fn with_out_dir(mut self, out_dir: impl Into<PathBuf>) -> Self {
        self.out_dir = Some(out_dir.into());
        self
    }

    /// Enables or disables mock generation.
    ///
    /// When enabled, generated traits will be annotated with `#[mockall::automock]`.
    /// Only client/server generator languages accept mock generation.
    pub fn with_mock(mut self, mock: bool) -> Self {
        self.mock = mock;
        self
    }

    /// Publishes a generated single-file artifact under the requested name.
    ///
    /// Supported for generators that emit a single primary JSON document:
    /// `openapi` (`openapi_{filename}.json`), `openrpc` (`openrpc_{filename}.json`),
    /// and `mcp` (`mcp_{filename}.json`).
    /// Generation uses a private directory, so concurrent calls do not share
    /// intermediate files. Supporting documents are published beside the
    /// destination before the completed artifact replaces it.
    ///
    /// Relative paths are resolved against the final output directory. Absolute
    /// paths are used as-is.
    pub fn with_output_filename(mut self, filename: impl Into<PathBuf>) -> Self {
        self.output_filename = Some(filename.into());
        self
    }

    /// Generates only this API version of a versioned contract.
    ///
    /// Accepts a `@version` enum member ident (`v2`) or its display value
    /// (`2.0`). Versioned contracts emit one module per version, so selecting
    /// one keeps SDK output single-versioned.
    pub fn with_api_version(mut self, version: impl Into<String>) -> Self {
        self.api_version = Some(version.into());
        self
    }

    /// Generates these API versions of a versioned contract.
    ///
    /// Accepts a comma separated list of member idents or display values, or
    /// `*` for every declared version.
    pub fn with_api_versions(mut self, versions: impl Into<String>) -> Self {
        self.api_versions = Some(versions.into());
        self
    }

    /// Selects the OpenAPI document version for the `openapi` generator.
    ///
    /// Accepts `auto` (the default, which upgrades the document to OpenAPI 3.2
    /// when the contract has streams) or `3.1` (which forces an OpenAPI 3.1
    /// document, rendering streams best-effort). Setting it for any other
    /// language is rejected.
    pub fn with_openapi_version(mut self, version: impl Into<String>) -> Self {
        self.target_options
            .insert(OPENAPI_VERSION_OPTION.to_string(), version.into());
        self
    }

    /// Enables or disables client-side artifact generation.
    pub fn with_client(mut self, value: bool) -> Self {
        self.client = value;
        self
    }

    /// Enables or disables server-side artifact generation.
    pub fn with_server(mut self, value: bool) -> Self {
        self.server = value;
        self
    }

    /// Generates artifacts for the provided IDL input files or library directories.
    ///
    /// Uses [`with_out_dir`](Self::with_out_dir) or Cargo's `OUT_DIR`, and
    /// runs `xidlc` from `PATH` unless the `bundle` feature is enabled.
    /// [`with_output_filename`](Self::with_output_filename) publishes a
    /// single-file artifact atomically from a private directory.
    ///
    /// # Errors
    ///
    /// Returns an error when `OUT_DIR` is missing, the configuration is invalid,
    /// the `xidlc` CLI is unavailable, generation fails, or the requested
    /// output rename cannot be completed.
    pub fn compile(&self, inputs: &[impl AsRef<Path>]) -> Result<(), Error> {
        let out_dir =
            match &self.out_dir {
                Some(path) => path.clone(),
                None => PathBuf::from(env::var("OUT_DIR").map_err(|err| {
                    Error::Config(format!("xidl-build: OUT_DIR is not set: {err}"))
                })?),
            };
        let inputs: Vec<PathBuf> = inputs.iter().map(|p| p.as_ref().to_path_buf()).collect();
        let mut spec = GenerateSpec {
            lang: self.lang.clone(),
            out_dir: out_dir.clone(),
            client: self.client,
            server: self.server,
            mock: self.mock,
            api_version: self.api_version.clone(),
            api_versions: self.api_versions.clone(),
            target_options: self.target_options.clone(),
            inputs,
        };
        spec.validate()?;

        let staged = self
            .output_filename
            .as_ref()
            .map(|name| {
                if out_dir == Path::new("-") {
                    return Err(Error::Config(
                        "xidl-build: with_output_filename is not supported when out_dir is '-'"
                            .to_string(),
                    ));
                }
                let document = OutputDocument::for_inputs(spec.canonical_lang(), &spec.inputs)?;
                let destination = if name.is_absolute() {
                    name.clone()
                } else {
                    out_dir.join(name)
                };
                Ok((StagedOutput::new(destination)?, document))
            })
            .transpose()?;
        if let Some((output, _)) = &staged {
            spec.out_dir = output.directory().to_path_buf();
        }

        #[cfg(feature = "bundle")]
        let result = BundleBackend.run(&spec);
        #[cfg(not(feature = "bundle"))]
        let result = CliBackend.run(&spec);
        result?;

        if let Some((output, document)) = staged {
            let source = document.resolve(&spec.out_dir)?;
            output.publish(&source)?;
        }
        Ok(())
    }
}
