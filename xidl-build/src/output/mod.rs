//! Isolated generation followed by publication on the destination filesystem.

#[cfg(test)]
mod tests;

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Error;

const MANIFEST_FILE_NAME: &str = "xidl.toml";

/// Identifies the single primary JSON document produced by an `openapi`,
/// `openrpc`, or `mcp` generation run inside a private staging directory.
pub(crate) struct OutputDocument {
    prefix: &'static str,
    expected_name: Option<String>,
}

impl OutputDocument {
    /// Builds the expected document matcher for `canonical_lang` and `inputs`.
    pub(crate) fn for_inputs(canonical_lang: &str, inputs: &[PathBuf]) -> Result<Self, Error> {
        let prefix = match canonical_lang {
            "openapi" => "openapi_",
            "openrpc" => "openrpc_",
            "mcp" => "mcp_",
            _ => {
                return Err(Error::Config(format!(
                    "xidl-build: with_output_filename is only supported for openapi/openrpc/mcp \
                     generators, got '{canonical_lang}'"
                )));
            }
        };
        let expected_name = match inputs.first() {
            Some(first) if inputs.len() == 1 && Self::is_library_input(first) => None,
            Some(first) => first
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(|stem| format!("{prefix}{stem}.json")),
            None => None,
        };
        Ok(Self {
            prefix,
            expected_name,
        })
    }

    /// Resolves the generated primary document inside the private staging directory.
    pub(crate) fn resolve(&self, out_dir: &Path) -> Result<PathBuf, Error> {
        match &self.expected_name {
            Some(default_name) => self.resolve_expected(out_dir, default_name),
            None => self.resolve_discovered(out_dir),
        }
    }

    fn is_library_input(path: &Path) -> bool {
        path.is_dir() || path.file_name() == Some(OsStr::new(MANIFEST_FILE_NAME))
    }

    fn resolve_expected(&self, out_dir: &Path, default_name: &str) -> Result<PathBuf, Error> {
        let exact = out_dir.join(default_name);
        if exact.is_file() {
            return Ok(exact);
        }
        let documents = Self::versioned_documents(out_dir, default_name)?;
        match documents.as_slice() {
            [] => Err(Error::Compile(format!(
                "xidl-build: generated file '{}' does not exist in '{}'",
                default_name,
                out_dir.display()
            ))),
            [single] => Ok(single.clone()),
            many => Err(Self::multiple_versions_error(many)),
        }
    }

    fn resolve_discovered(&self, out_dir: &Path) -> Result<PathBuf, Error> {
        let documents = self.prefixed_documents(out_dir)?;
        match documents.as_slice() {
            [] => Err(Error::Compile(format!(
                "xidl-build: no generated '{}*.json' document found in '{}'",
                self.prefix,
                out_dir.display()
            ))),
            [single] => Ok(single.clone()),
            many if self.all_versions_of_same_unit(many) => {
                Err(Self::multiple_versions_error(many))
            }
            many => Err(Error::Compile(format!(
                "xidl-build: generated output contains multiple documents ({}); \
                 pass a single IDL file or omit with_output_filename",
                Self::join_file_names(many)
            ))),
        }
    }

    /// Versioned documents of a single-file generator, e.g.
    /// `openapi_petstore.v1.json` for `openapi_petstore.json`.
    fn versioned_documents(out_dir: &Path, default_name: &str) -> Result<Vec<PathBuf>, Error> {
        let Some(base) = default_name.strip_suffix(".json") else {
            return Ok(Vec::new());
        };
        let mut documents = Vec::new();
        for entry in fs::read_dir(out_dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(rest) = file_name.strip_prefix(base) else {
                continue;
            };
            if rest.starts_with('.') && file_name.ends_with(".json") {
                documents.push(path);
            }
        }
        documents.sort();
        Ok(documents)
    }

    fn prefixed_documents(&self, out_dir: &Path) -> Result<Vec<PathBuf>, Error> {
        let mut documents = Vec::new();
        for entry in fs::read_dir(out_dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if file_name.starts_with(self.prefix) && file_name.ends_with(".json") {
                documents.push(path);
            }
        }
        documents.sort();
        Ok(documents)
    }

    fn all_versions_of_same_unit(&self, documents: &[PathBuf]) -> bool {
        let mut unit_base: Option<&str> = None;
        for path in documents {
            let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                return false;
            };
            let Some(without_ext) = file_name.strip_suffix(".json") else {
                return false;
            };
            let Some((base, version)) = without_ext.rsplit_once('.') else {
                return false;
            };
            let Some(stem) = base.strip_prefix(self.prefix) else {
                return false;
            };
            if stem.is_empty() || version.is_empty() {
                return false;
            }
            match unit_base {
                None => unit_base = Some(base),
                Some(expected) if expected == base => {}
                Some(_) => return false,
            }
        }
        unit_base.is_some()
    }

    fn multiple_versions_error(documents: &[PathBuf]) -> Error {
        Error::Compile(format!(
            "xidl-build: generated output has one document per API version ({}); \
             select one with Builder::with_api_version",
            Self::join_file_names(documents)
        ))
    }

    fn join_file_names(paths: &[PathBuf]) -> String {
        paths
            .iter()
            .filter_map(|path| path.file_name().and_then(|name| name.to_str()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// A private generation directory and the file it will publish.
pub(crate) struct StagedOutput {
    directory: tempfile::TempDir,
    destination: PathBuf,
}

impl StagedOutput {
    /// Creates staging beside the destination so publication can use rename.
    pub(crate) fn new(destination: PathBuf) -> Result<Self, Error> {
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let directory = tempfile::Builder::new()
            .prefix(".xidl-build-stage-")
            .tempdir_in(parent)?;
        Ok(Self {
            directory,
            destination,
        })
    }

    /// Directory owned exclusively by this generation request.
    pub(crate) fn directory(&self) -> &Path {
        self.directory.path()
    }

    /// Publishes supporting files before replacing the entry document.
    pub(crate) fn publish(self, source: &Path) -> Result<(), Error> {
        let parent = self
            .destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if let Some(name) = self.destination.file_name() {
            let companion = self.directory().join(name);
            if companion != source && companion.exists() {
                return Err(Error::Config(format!(
                    "xidl-build: output filename '{}' conflicts with a generated supporting document",
                    self.destination.display()
                )));
            }
        }
        Self::publish_directory(self.directory(), parent, source)?;
        fs::rename(source, &self.destination)?;
        Ok(())
    }

    fn publish_directory(from: &Path, to: &Path, entry: &Path) -> Result<(), Error> {
        fs::create_dir_all(to)?;
        for item in fs::read_dir(from)? {
            let item = item?;
            let source = item.path();
            if source == entry {
                continue;
            }
            let destination = to.join(item.file_name());
            if item.file_type()?.is_dir() {
                Self::publish_directory(&source, &destination, entry)?;
            } else {
                fs::rename(source, destination)?;
            }
        }
        Ok(())
    }
}
