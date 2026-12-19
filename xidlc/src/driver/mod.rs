mod generate;
pub use generate::Generator;

mod compilation;
mod compilation_output;
mod generate_session;
#[cfg(feature = "cli")]
mod linter_session;
mod out_file;
mod properties;
mod session_pool;
mod utils;

#[cfg(feature = "cli")]
pub(crate) use compilation::CompilationBuilder;
#[cfg(feature = "cli")]
pub(crate) use linter_session::LinterSession;

#[cfg(test)]
mod tests;

use crate::driver::out_file::OutputTargetTrait;
use crate::error::IdlcResult;
use crate::fmt::WhitespaceFormatter;
use crate::jsonrpc::ArtifactFile;
use crate::library::{LibraryLoader, MOUNT_PROPERTY, ResolvedInputs};
use crate::units::UnitGraph;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use crate::jsonrpc::{JSON_SCHEMA_ID_PROPERTY, OPENAPI_VERSION_PROPERTY};

#[derive(Debug, Clone)]
pub struct ArgsGenerate {
    pub lang: String,
    pub out_dir: String,
    pub client: bool,
    pub server: bool,
    pub dry_run: bool,
    pub mock: bool,
    /// One API version of a versioned contract, by member ident or value.
    pub api_version: Option<String>,
    /// Several API versions, comma separated, or `*` for every version.
    pub api_versions: Option<String>,
    /// OpenAPI document version: `auto` (default) or `3.1`.
    pub openapi_version: Option<String>,
    pub files: Vec<PathBuf>,
}

impl ArgsGenerate {
    pub fn generator_props(&self) -> HashMap<String, serde_json::Value> {
        let mut props = HashMap::from([
            ("enable_client".into(), self.client.into()),
            ("enable_server".into(), self.server.into()),
            ("mock".into(), self.mock.into()),
        ]);
        if let Some(version) = &self.openapi_version {
            props.insert(
                OPENAPI_VERSION_PROPERTY.to_string(),
                serde_json::Value::String(version.clone()),
            );
        }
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

    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    pub fn content(&self) -> &str {
        self.content.as_str()
    }
}

pub struct Driver {
    args: ArgsGenerate,
    extra_props: HashMap<String, serde_json::Value>,
}

impl Driver {
    pub fn run(args: ArgsGenerate) -> IdlcResult<()> {
        Self::run_with_props(args, HashMap::new())
    }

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

    pub(crate) fn run_resolved_with_props(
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

        let mut generator = generate::Generator::new(self.args.lang.clone());
        let mut props = self.args.generator_props();
        if !resolved.mounts().is_empty() {
            props.insert(MOUNT_PROPERTY.to_string(), resolved.mount_property());
        }
        props.extend(self.extra_props);

        // Imports name other units, so the inputs are walked into a graph first
        // and every unit it reaches is generated exactly once.
        let graph = UnitGraph::build(resolved.files(), resolved.mounts())?;
        crate::jsonrpc::Plugin::from_name(&self.args.lang).validate_graph(&graph, &props)?;
        let properties = generator.get_properties_for_lang()?;
        if properties
            .get("generation_scope")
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
