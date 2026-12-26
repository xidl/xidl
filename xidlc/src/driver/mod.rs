pub mod frontend;
mod generate;
pub use generate::Generator;

mod compilation;
mod compilation_output;
mod generate_session;
#[cfg(feature = "cli")]
mod lint;
#[cfg(feature = "cli")]
mod linter_session;
mod manifest;
mod out_file;
mod properties;
mod session_pool;
mod utils;

#[cfg(feature = "cli")]
pub use lint::{LintDriver, LintFinding, LintOptions, LintOutcome, LintReporter};
pub use manifest::ManifestGenerate;

#[cfg(test)]
mod tests;

use crate::diagnostic::DiagnosticRunner;
use crate::driver::out_file::OutputTargetTrait;
use crate::error::IdlcResult;
use crate::fmt::WhitespaceFormatter;
use crate::jsonrpc::ArtifactFile;
use crate::library::{
    LibraryLoader, LoadedManifest, MOUNT_PROPERTY, PluginSession, ResolvedInputs,
};
use crate::targets::{
    ENABLE_CLIENT_PROPERTY, ENABLE_SERVER_PROPERTY, GENERATION_SCOPE_PROPERTY, MOCK_PROPERTY,
};
use crate::units::UnitGraph;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Generation arguments accepted by [`Driver`].
#[derive(Debug, Clone)]
pub struct ArgsGenerate {
    /// Target language or external plugin name.
    pub lang: String,
    /// Output directory for generated artifacts.
    pub out_dir: String,
    /// Enable client code generation.
    pub client: bool,
    /// Enable server code generation.
    pub server: bool,
    /// Run generation without writing output files.
    pub dry_run: bool,
    /// Generate mock implementations when supported by the target.
    pub mock: bool,
    /// One API version of a versioned contract, by member ident or value.
    pub api_version: Option<String>,
    /// Several API versions, comma separated, or `*` for every version.
    pub api_versions: Option<String>,
    /// Target-specific generator options forwarded into stage properties.
    pub target_props: HashMap<String, serde_json::Value>,
    /// Input IDL files or library manifests.
    pub files: Vec<PathBuf>,
}

impl ArgsGenerate {
    /// Creates a generation request for `lang`, writing artifacts to `out_dir` from `files`.
    pub fn new(lang: impl Into<String>, out_dir: impl Into<String>, files: Vec<PathBuf>) -> Self {
        Self {
            lang: lang.into(),
            out_dir: out_dir.into(),
            client: false,
            server: true,
            dry_run: false,
            mock: false,
            api_version: None,
            api_versions: None,
            target_props: HashMap::new(),
            files,
        }
    }

    /// Sets whether client code generation is enabled.
    pub fn with_client(mut self, client: bool) -> Self {
        self.client = client;
        self
    }

    /// Sets whether server code generation is enabled.
    pub fn with_server(mut self, server: bool) -> Self {
        self.server = server;
        self
    }

    /// Sets whether mock code generation is enabled.
    pub fn with_mock(mut self, mock: bool) -> Self {
        self.mock = mock;
        self
    }

    /// Sets whether generation should skip writing output files.
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Sets a single API version selector for versioned contracts.
    pub fn with_api_version(mut self, version: Option<String>) -> Self {
        self.api_version = version;
        self
    }

    /// Sets a multi-version selector (`v1,v2` or `*`) for versioned contracts.
    pub fn with_api_versions(mut self, versions: Option<String>) -> Self {
        self.api_versions = versions;
        self
    }

    /// Attaches one target-specific string option to this generation request.
    pub fn with_target_option(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.target_props
            .insert(key.into(), serde_json::Value::String(value.into()));
        self
    }

    /// Builds the parser and generator properties map for these arguments.
    pub fn generator_props(&self) -> HashMap<String, serde_json::Value> {
        let mut props = HashMap::from([
            (ENABLE_CLIENT_PROPERTY.into(), self.client.into()),
            (ENABLE_SERVER_PROPERTY.into(), self.server.into()),
            (MOCK_PROPERTY.into(), self.mock.into()),
        ]);
        props.extend(self.target_props.clone());
        if let Some(version) = &self.api_version {
            props.insert(
                xidl_parser::versioning::API_VERSION_PROPERTY.to_string(),
                serde_json::Value::String(version.clone()),
            );
        }
        if let Some(versions) = &self.api_versions {
            props.insert(
                xidl_parser::versioning::API_VERSIONS_PROPERTY.to_string(),
                serde_json::Value::String(versions.clone()),
            );
        }
        props
    }
}

/// One formatted file artifact produced by code generation.
pub struct File {
    path: String,
    content: String,
}

impl File {
    /// Converts a generator file artifact into a formatted output file.
    pub(super) fn from_artifact(data: ArtifactFile) -> Self {
        Self {
            path: data.path,
            content: WhitespaceFormatter::format(&data.content),
        }
    }

    /// Relative output path of this generated file.
    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    /// Formatted file contents.
    pub fn content(&self) -> &str {
        self.content.as_str()
    }
}

/// Top-level code generation driver.
pub struct Driver {
    args: ArgsGenerate,
    extra_props: HashMap<String, serde_json::Value>,
}

impl Driver {
    /// Resolves inputs and runs generation for `args`.
    pub fn run(args: ArgsGenerate) -> IdlcResult<()> {
        Self::run_with_props(args, HashMap::new())
    }

    /// Resolves inputs and runs generation with additional generator properties.
    pub fn run_with_props(
        args: ArgsGenerate,
        extra_props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<()> {
        let resolved = LibraryLoader::new().resolve(&args.files)?;
        Self::run_resolved_with_props(args, resolved, extra_props)
    }

    /// Runs generation with library inputs already expanded by the CLI.
    pub fn run_resolved(args: ArgsGenerate, resolved: ResolvedInputs) -> IdlcResult<()> {
        Self::run_resolved_with_props(args, resolved, HashMap::new())
    }

    /// Discovers `request.manifest` and runs its declared `[[generate]]` targets.
    pub fn run_manifest(request: ManifestGenerate) -> IdlcResult<()> {
        manifest::ManifestGenerator::new(request).run()
    }

    /// Resolves inputs once for `loaded` and runs its declared `[[generate]]` targets.
    pub fn run_manifest_loaded(
        request: ManifestGenerate,
        loaded: LoadedManifest,
    ) -> IdlcResult<()> {
        manifest::ManifestGenerator::new(request).run_loaded(loaded)
    }

    /// Runs `loaded`'s declared `[[generate]]` targets using pre-resolved inputs.
    pub fn run_manifest_resolved(
        request: ManifestGenerate,
        loaded: LoadedManifest,
        resolved: ResolvedInputs,
    ) -> IdlcResult<()> {
        manifest::ManifestGenerator::new(request).run_resolved(loaded, resolved)
    }

    fn run_resolved_with_props(
        args: ArgsGenerate,
        resolved: ResolvedInputs,
        extra_props: HashMap<String, serde_json::Value>,
    ) -> IdlcResult<()> {
        Self { args, extra_props }.execute(resolved)
    }

    fn execute(self, resolved: ResolvedInputs) -> IdlcResult<()> {
        let output = match self.args.dry_run {
            true => out_file::OutputTarget::new_dummy(),
            false => out_file::OutputTarget::new_real(&self.args.out_dir)?,
        };

        resolved.check_compiler()?;

        let plugins =
            PluginSession::from_manifests_locked(resolved.manifests(), resolved.is_locked());
        let mut generator = generate::Generator::with_plugins(self.args.lang.clone(), plugins);
        let mut props = self.args.generator_props();
        if !resolved.mounts().is_empty() {
            props.insert(MOUNT_PROPERTY.to_string(), resolved.mount_property());
        }
        props.extend(self.extra_props);

        // Imports name other units, so the inputs are walked into a graph first
        // and every unit it reaches is generated exactly once.
        let graph = UnitGraph::from_inputs(&resolved)
            .map_err(|err| DiagnosticRunner::new_idl().from_import_error(err))?;
        let properties = generator.get_properties_for_lang()?;
        if properties
            .get(GENERATION_SCOPE_PROPERTY)
            .and_then(serde_json::Value::as_str)
            == Some("compilation")
        {
            let mut compilation_props = properties;
            compilation_props.extend(props);
            let files =
                generator.generate_compilation(&graph, compilation_props, resolved.files())?;
            return if self.args.dry_run {
                Ok(())
            } else {
                compilation_output::CompilationOutput::new(&self.args.out_dir, &self.args.lang)
                    .write(files)
            };
        }
        for files in generator.generate_units(&graph, &props)? {
            output.write_files(files)?;
        }

        Ok(())
    }
}

/// Generates target artifacts directly from an in-memory IDL source string.
pub fn generate_from_source(
    lang: &str,
    idl: &str,
    props: HashMap<String, serde_json::Value>,
) -> IdlcResult<Vec<File>> {
    let mut generator = Generator::new(lang.into());
    generator.generate_from_idl(idl, Path::new("input.idl"), props)
}
