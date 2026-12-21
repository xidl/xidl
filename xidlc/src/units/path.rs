use std::path::{Component, Path, PathBuf};

/// A logical unit name. Only manifest imports inherit their parent's directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum UnitPath {
    Direct(String),
    Manifest(String),
}

impl UnitPath {
    pub(super) fn as_str(&self) -> &str {
        match self {
            Self::Direct(path) | Self::Manifest(path) => path,
        }
    }

    pub(super) fn manifest(path: &Path) -> Self {
        // Normalize in the logical mount tree, independent of the current directory.
        // The target decides whether a path outside the tree is usable.
        let mut normalized = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir if normalized.file_name().is_some() => {
                    normalized.pop();
                }
                other => normalized.push(other.as_os_str()),
            }
        }
        Self::Manifest(
            normalized
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
        )
    }
}

/// An `import` path split into its target and its trailing version selector.
///
/// A path of the form `"pkg/util.idl@v1"` names the file `pkg/util.idl` and
/// binds `v1` as the default API version of every reference to that unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPath {
    target: String,
    version: Option<String>,
}

impl ImportPath {
    /// Splits `raw` at its trailing `@<version>` selector.
    ///
    /// A leading `@` belongs to the path, so `"@xidl/http"` keeps its name.
    pub fn parse(raw: &str) -> Self {
        let split = raw.rfind('@').filter(|index| *index > 0);
        let Some(index) = split else {
            return Self {
                target: raw.to_string(),
                version: None,
            };
        };
        let (target, selector) = raw.split_at(index);
        let selector = selector.trim_start_matches('@');
        if selector.is_empty() {
            return Self {
                target: raw.to_string(),
                version: None,
            };
        }
        Self {
            target: target.to_string(),
            version: Some(selector.to_string()),
        }
    }

    /// The path part, without any version selector.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The API version this import binds, when it carries a selector.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// The reference prefix: the last path segment without its `.idl` suffix.
    ///
    /// Returns `None` for paths without a usable name, such as `"/"` or `".."`.
    pub fn prefix(&self) -> Option<String> {
        let trimmed = self.target.trim_end_matches('/');
        let last = trimmed.rsplit('/').next()?;
        let name = last.strip_suffix(".idl").unwrap_or(last);
        if name.is_empty() || name == "." || name == ".." {
            return None;
        }
        Some(name.to_string())
    }
}
