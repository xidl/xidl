//! Go model files, HTTP files and import references share one unit layout.
use super::definition;
use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::go_package_name;
use crate::units::{FROM_MANIFEST_PROPERTY, IMPORT_PROPERTY, UNIT_PATH_PROPERTY};
use std::borrow::Cow;
use std::path::Path;
use xidl_parser::hir::ParserProperties;

pub(super) enum GoLayout {
    Direct,
    Manifest,
}

impl GoLayout {
    pub(super) fn of(props: &ParserProperties) -> Self {
        match props
            .get(FROM_MANIFEST_PROPERTY)
            .and_then(serde_json::Value::as_bool)
        {
            Some(true) => Self::Manifest,
            _ => Self::Direct,
        }
    }

    pub(super) fn directory<'a>(&self, unit: &'a str) -> Option<Cow<'a, str>> {
        match unit.rsplit_once('/') {
            Some((dir, _)) if !dir.is_empty() => Some(Cow::Borrowed(dir)),
            _ if matches!(self, Self::Manifest) => Some(Cow::Owned(go_package_name(
                unit.strip_suffix(".idl").unwrap_or(unit),
            ))),
            _ => None,
        }
    }

    // An import-only REST unit never reaches either renderer.
    fn check_imports(&self, props: &ParserProperties) -> IdlcResult<()> {
        if let Self::Direct = self
            && let Some(unit) = props
                .get(IMPORT_PROPERTY)
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| item.get("unit")?.as_str())
                .find(|unit| self.directory(unit).is_none())
        {
            return Err(IdlcError::rpc(format!(
                "Go cannot import sibling unit '{unit}' into the same directory. Place imported units in subdirectories, use #include, or compile via xidl.toml."
            )));
        }
        Ok(())
    }
}

pub(crate) struct GoFile {
    pub(crate) package: String,
    pub(crate) stem: String,
}

impl GoFile {
    pub(crate) fn new(
        input: &Path,
        props: &ParserProperties,
        explicit: Option<&str>,
    ) -> IdlcResult<Self> {
        let layout = GoLayout::of(props);
        layout.check_imports(props)?;
        let fallback = input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let Some(unit) = props
            .get(UNIT_PATH_PROPERTY)
            .and_then(serde_json::Value::as_str)
        else {
            let package = Self::checked_package_name(explicit.unwrap_or(fallback), input)?;
            return Ok(Self {
                stem: package.clone(),
                package,
            });
        };
        if matches!(layout, GoLayout::Manifest)
            && !Path::new(unit)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(IdlcError::rpc(format!(
                "Go unit '{}' is outside its xidl.toml directory. Place it under the manifest or mount it as a dependency.",
                input.display()
            )));
        }
        let directory = layout.directory(unit);
        let stem = unit.strip_suffix(".idl").unwrap_or(unit);
        let (raw, manifest_root) = match directory.as_deref() {
            // Validate the original stem before using its normalized directory name.
            Some(dir) if !unit.contains('/') => (stem, Some(dir)),
            Some(dir) => (dir.rsplit('/').next().unwrap_or(dir), None),
            None => (explicit.unwrap_or(fallback), None),
        };
        let package = Self::checked_package_name(raw, input)?;
        let stem = if let Some(dir) = manifest_root {
            if let Some(name) = explicit {
                let explicit_package = Self::checked_package_name(name, input)?;
                if explicit_package != package {
                    return Err(IdlcError::rpc(format!(
                        "Go package '{name}' conflicts with manifest unit '{unit}' (package '{package}'). Rename the file or remove the package pragma."
                    )));
                }
            }
            format!("{dir}/{stem}")
        } else {
            stem.to_owned()
        };
        Ok(Self { package, stem })
    }

    fn checked_package_name(raw: &str, input: &Path) -> IdlcResult<String> {
        let name = go_package_name(raw);
        if raw.trim().is_empty() || !definition::is_package_identifier(&name) {
            return Err(IdlcError::rpc(format!(
                "Invalid Go package {raw:?} in '{}': expected a non-blank Go identifier that is not a keyword",
                input.display()
            )));
        }
        Ok(name)
    }
}
