use super::error::ImportError;
use super::path::{ImportPath, UnitPath};
use super::refs::PreparedSource;
use super::scan::{DeclaredImports, ImportDecl};
use super::spec::{ImportSpec, ImportSpecParts, Unit, UnitParts};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Entry file a directory import resolves to.
const INDEX_FILE: &str = "index.idl";

/// Depth first walk that turns import declarations into units.
pub(super) struct UnitBuilder<'a> {
    mounts: &'a BTreeMap<String, PathBuf>,
    units: Vec<Unit>,
    by_file: BTreeMap<PathBuf, usize>,
    prefixes: BTreeMap<String, PathBuf>,
    stack: Vec<PathBuf>,
}

impl<'a> UnitBuilder<'a> {
    /// Creates a builder that resolves imports against `mounts`.
    pub(super) fn new(mounts: &'a BTreeMap<String, PathBuf>) -> Self {
        Self {
            mounts,
            units: Vec::new(),
            by_file: BTreeMap::new(),
            prefixes: BTreeMap::new(),
            stack: Vec::new(),
        }
    }

    /// Consumes the builder, returning collected units in dependency order.
    pub(super) fn into_units(self) -> Vec<Unit> {
        self.units
    }

    /// Adds one compiler input under the prefix its file name provides.
    pub(super) fn add_root(
        &mut self,
        path: &Path,
        manifest: Option<&Path>,
    ) -> Result<(), ImportError> {
        let prefix = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| ImportError::InvalidPath {
                importer: path.to_path_buf(),
                import: path.display().to_string(),
                reason: "the file name provides no reference prefix".to_string(),
            })?;
        let unit_path = match manifest {
            Some(dir) => {
                let root = Self::identity(&dir.join("."));
                let file = Self::identity(path);
                UnitPath::manifest(file.strip_prefix(&root).unwrap_or(&file))
            }
            None => UnitPath::Direct(Self::root_unit_path(path)),
        };
        self.visit(path.to_path_buf(), prefix.to_string(), unit_path)
    }

    /// Path a root input is known by: the path it was given, relative to the
    /// working directory, and its file name when it was given as an absolute
    /// path, so a target never lays output out beside the source.
    fn root_unit_path(path: &Path) -> String {
        if path.is_absolute() {
            return path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
        }
        Self::strip_leading_dot(path.display().to_string())
    }

    /// Registers `file` as the unit named `prefix`, resolving its imports.
    fn visit(&mut self, file: PathBuf, prefix: String, path: UnitPath) -> Result<(), ImportError> {
        let identity = Self::identity(&file);
        if self.stack.contains(&identity) {
            let mut chain = self.stack.clone();
            chain.push(identity);
            return Err(ImportError::Cycle { chain });
        }
        if let Some(index) = self.by_file.get(&identity).copied() {
            let existing = self.units[index].prefix();
            if existing != prefix {
                return Err(ImportError::UnitAliased {
                    file,
                    first: existing.to_string(),
                    second: prefix,
                });
            }
            return Ok(());
        }

        let source = Self::read(&file)?;
        let typed = Self::parse(&file, &source, self.mounts)?;
        let imports = self.resolve_imports(&file, &typed, &path)?;
        let prepared = PreparedSource::of(&source, &Self::bindings(&imports))?;
        let typed = if prepared.source() == source {
            typed
        } else {
            Self::parse(&file, prepared.source(), self.mounts)?
        };

        self.stack.push(identity.clone());
        for import in &imports {
            self.visit(
                import.file().to_path_buf(),
                import.prefix().to_string(),
                import.unit_path.clone(),
            )?;
        }
        self.stack.pop();

        self.register_prefix(&prefix, &file)?;
        self.by_file.insert(identity, self.units.len());
        self.units.push(Unit::new(UnitParts {
            file,
            prefix,
            imports,
            prepared,
            typed_ast: typed,
            path,
        }));
        Ok(())
    }

    /// Drops the `./` a written path may start with.
    fn strip_leading_dot(path: String) -> String {
        path.strip_prefix("./").map(str::to_string).unwrap_or(path)
    }

    /// Version each import bound, keyed by the reference prefix it uses.
    fn bindings(imports: &[ImportSpec]) -> BTreeMap<String, Option<String>> {
        imports
            .iter()
            .map(|import| {
                (
                    import.prefix().to_string(),
                    import.version().map(str::to_string),
                )
            })
            .collect()
    }

    /// Resolves every import declaration of one file.
    fn resolve_imports(
        &self,
        file: &Path,
        typed_ast: &xidl_parser::typed_ast::Specification,
        origin: &UnitPath,
    ) -> Result<Vec<ImportSpec>, ImportError> {
        let declared = DeclaredImports::of(typed_ast);
        let mut imports: Vec<ImportSpec> = Vec::new();
        for declaration in declared.into_decls() {
            let raw = match declaration {
                ImportDecl::Path(path) => path,
                ImportDecl::Scoped(scope) => {
                    return Err(ImportError::Unquoted {
                        importer: file.to_path_buf(),
                        scope,
                    });
                }
            };
            let import = self.resolve_import(file, &raw, origin)?;
            let duplicate = imports.iter().any(|existing| {
                existing.prefix() == import.prefix() && existing.file() == import.file()
            });
            if !duplicate {
                imports.push(import);
            }
        }
        Ok(imports)
    }

    /// Parses one unit with the resolver that expands its includes.
    fn parse(
        file: &Path,
        source: &str,
        mounts: &BTreeMap<String, PathBuf>,
    ) -> Result<xidl_parser::typed_ast::Specification, ImportError> {
        let mut resolver = crate::library::include_resolver(mounts);
        xidl_parser::parser::parser_text_with_resolver(source, file.to_str(), &mut *resolver)
            .map_err(|error| ImportError::from_parse_error(file, source, error))
    }

    /// Resolves one import path relative to its importer or a mount.
    fn resolve_import(
        &self,
        importer: &Path,
        raw: &str,
        origin: &UnitPath,
    ) -> Result<ImportSpec, ImportError> {
        let path = ImportPath::parse(raw);
        let prefix = path.prefix().ok_or_else(|| ImportError::InvalidPath {
            importer: importer.to_path_buf(),
            import: raw.to_string(),
            reason: "the path has no name to reference the unit by".to_string(),
        })?;
        let (file, unit_path) = self.resolve_target(importer, path.target(), origin)?;
        let unit_path = match origin {
            UnitPath::Direct(_) => UnitPath::Direct(unit_path),
            UnitPath::Manifest(_) => UnitPath::manifest(Path::new(&unit_path)),
        };
        Ok(ImportSpec::new(ImportSpecParts {
            prefix,
            version: path.version().map(str::to_string),
            path: raw.to_string(),
            file,
            unit_path,
        }))
    }

    /// Turns an import target into the IDL file it names.
    fn resolve_target(
        &self,
        importer: &Path,
        target: &str,
        origin: &UnitPath,
    ) -> Result<(PathBuf, String), ImportError> {
        let (root, rest, unit_path) = self.split_mount(importer, target, origin);
        let candidate = root.join(rest);
        if candidate.is_dir() {
            let entry = candidate.join(INDEX_FILE);
            if entry.is_file() {
                return Ok((entry, format!("{unit_path}/{INDEX_FILE}")));
            }
            return Err(ImportError::Unresolved {
                importer: importer.to_path_buf(),
                import: target.to_string(),
                reason: format!(
                    "{} is a directory without an {INDEX_FILE}",
                    candidate.display()
                ),
            });
        }
        if candidate.is_file() {
            return Ok((candidate, unit_path));
        }
        Err(ImportError::Unresolved {
            importer: importer.to_path_buf(),
            import: target.to_string(),
            reason: format!("no IDL file at {}", candidate.display()),
        })
    }

    /// Picks the directory an import path is resolved against.
    ///
    /// A first segment that names a mount resolves inside that package, which
    /// mirrors how `#include "<name>/<file>"` reaches a dependency.
    fn split_mount(
        &self,
        importer: &Path,
        target: &str,
        origin: &UnitPath,
    ) -> (PathBuf, String, String) {
        let (name, rest) = match target.split_once('/') {
            Some((name, rest)) => (name, rest),
            None => (target, ""),
        };
        match self.mounts.get(name) {
            Some(root) => {
                let rest = rest.to_string();
                let unit_path = Self::join_unit_path(name, &rest);
                (root.clone(), rest, unit_path)
            }
            None => (
                importer
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .to_path_buf(),
                target.to_string(),
                match origin {
                    UnitPath::Direct(_) => Self::strip_leading_dot(target.to_string()),
                    UnitPath::Manifest(parent) => Path::new(parent)
                        .with_file_name(target)
                        .to_string_lossy()
                        .into_owned(),
                },
            ),
        }
    }

    /// VFS path of a dependency that a mount resolved.
    fn join_unit_path(mount: &str, rest: &str) -> String {
        let rest = rest.trim_matches('/');
        if rest.is_empty() {
            mount.to_string()
        } else {
            format!("{mount}/{rest}")
        }
    }

    /// Rejects a prefix already claimed by another unit.
    fn register_prefix(&mut self, prefix: &str, file: &Path) -> Result<(), ImportError> {
        if let Some(first) = self.prefixes.get(prefix) {
            return Err(ImportError::PrefixConflict {
                prefix: prefix.to_string(),
                first: first.clone(),
                second: file.to_path_buf(),
            });
        }
        self.prefixes.insert(prefix.to_string(), file.to_path_buf());
        Ok(())
    }

    /// Reads one unit, naming it when it cannot be loaded.
    fn read(file: &Path) -> Result<String, ImportError> {
        fs::read_to_string(file).map_err(|source| ImportError::Io {
            path: file.to_path_buf(),
            source,
        })
    }

    /// Identity of a unit: the canonical path when the filesystem knows it.
    fn identity(file: &Path) -> PathBuf {
        fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf())
    }
}
