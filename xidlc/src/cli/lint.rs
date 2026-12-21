use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use xidl_parser::diagnostic::{AstDiagnosticPass, DiagnosticBag, Severity};
use xidl_parser::error::ParseError;
use xidl_parser::lint::AnnotationLintPass;
use xidl_parser::parser::FsIncludeResolver;
use xidl_parser::pipeline::{DiagnoseOptions, HirProjectionKind, Pipeline};

use crate::diagnostic::DiagnosticDisplay;
use crate::driver::{CompilationBuilder, LinterSession};
use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::LintParams;
use crate::library::{LibraryLoader, MOUNT_PROPERTY, PluginSession, include_resolver};
use crate::units::{ImportError, UnitGraph};

#[derive(Debug, Args)]
pub(super) struct ArgsLint {
    /// Treat diagnostics of this severity as errors.
    #[arg(long, value_enum)]
    deny: Option<Deny>,
    /// Also run semantic, versioning, and protocol diagnostic passes on complete contracts.
    #[arg(long, default_value_t = false)]
    full: bool,
    /// Protocol rule set to validate (implies `--full`).
    #[arg(long, value_enum)]
    protocol: Option<LintProtocol>,
    /// Run an external xidl-<name> linter after full checks. Repeat to run several in order.
    #[arg(long = "plugin", value_name = "NAME")]
    plugins: Vec<String>,
    /// IDL source files to check.
    #[arg(required = true, num_args = 1..)]
    files: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Deny {
    Warnings,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum LintProtocol {
    Http,
    Jsonrpc,
    Rpc,
}

impl LintProtocol {
    fn into_kind(self) -> HirProjectionKind {
        match self {
            Self::Http => HirProjectionKind::Http,
            Self::Jsonrpc => HirProjectionKind::JsonRpc,
            Self::Rpc => HirProjectionKind::Rpc,
        }
    }
}

impl ArgsLint {
    pub(super) fn execute(self) -> IdlcResult<()> {
        if !self.plugins.is_empty() {
            return self.lint_with_plugins();
        }
        let mut failed = false;
        for file in &self.files {
            let filename = file.display().to_string();
            let (source, diagnostics) = match self.lint_file(file) {
                Ok(result) => result,
                Err(IdlcError::LintFailed) => {
                    failed = true;
                    continue;
                }
                Err(err) => {
                    eprintln!("{filename}: {err}");
                    failed = true;
                    continue;
                }
            };
            failed |= self.report(&filename, &source, &diagnostics);
        }
        if failed {
            Err(IdlcError::LintFailed)
        } else {
            Ok(())
        }
    }

    fn report(&self, filename: &str, source: &str, diagnostics: &DiagnosticBag) -> bool {
        for diagnostic in diagnostics.as_slice() {
            DiagnosticDisplay::new(filename, source, diagnostic).print();
        }
        diagnostics.has_errors() || (self.deny.is_some() && !diagnostics.as_slice().is_empty())
    }

    fn lint_graph(files: &[PathBuf], mounts: &BTreeMap<String, PathBuf>) -> IdlcResult<UnitGraph> {
        match UnitGraph::build(files, mounts) {
            Ok(graph) => Ok(graph),
            Err(ImportError::Diagnostics {
                path,
                source,
                diagnostics,
            }) => {
                for diagnostic in &diagnostics {
                    DiagnosticDisplay::new(&path.to_string_lossy(), &source, diagnostic).print();
                }
                Err(IdlcError::LintFailed)
            }
            Err(err) => Err(err.into()),
        }
    }

    fn lint_file(&self, file: &Path) -> IdlcResult<(String, DiagnosticBag)> {
        if !self.full && self.protocol.is_none() {
            let source = std::fs::read_to_string(file)?;
            let bag = Self::lint_fragment(&source)?;
            return Ok((source, bag));
        }
        // Use the generator's prepared AST and imported declarations for full lint.
        let graph = Self::lint_graph(&[file.to_owned()], &Default::default())?;
        let unit = graph.units().last().ok_or_else(|| {
            IdlcError::Contract("missing lint input in the compilation graph".into())
        })?;
        let mut options =
            DiagnoseOptions::new(file).with_integer_imports(graph.integer_imports(unit));
        options.struct_fields = graph.struct_fields(unit);
        if let Some(protocol) = self.protocol {
            options = options.with_protocol(protocol.into_kind());
        }
        let bag =
            Pipeline::diagnose_typed_ast(unit.typed_ast().clone(), options, &mut FsIncludeResolver);
        Ok((unit.source().to_owned(), bag))
    }

    fn lint_with_plugins(&self) -> IdlcResult<()> {
        let resolved = LibraryLoader::new().resolve(&self.files)?;
        resolved.check_compiler()?;
        let graph = Self::lint_graph(resolved.files(), resolved.mounts())?;
        let mut resolver = include_resolver(resolved.mounts());
        let mut failed = false;
        let mut invalid = false;
        let mut sources = HashMap::new();
        for unit in graph.units() {
            let mut options =
                DiagnoseOptions::new(unit.file()).with_integer_imports(graph.integer_imports(unit));
            options.struct_fields = graph.struct_fields(unit);
            if let Some(protocol) = self.protocol {
                options = options.with_protocol(protocol.into_kind());
            }
            let diagnostics =
                Pipeline::diagnose_typed_ast(unit.typed_ast().clone(), options, &mut *resolver);
            let filename = unit.file().to_string_lossy();
            failed |= self.report(&filename, unit.source(), &diagnostics);
            invalid |= diagnostics.has_errors();
            sources.insert(unit.prefix(), (filename, unit.source()));
        }
        if invalid {
            return Err(IdlcError::LintFailed);
        }

        let mut properties = HashMap::new();
        if !resolved.mounts().is_empty() {
            properties.insert(MOUNT_PROPERTY.to_owned(), resolved.mount_property());
        }
        let hir_kind = match self.protocol.unwrap_or(LintProtocol::Rpc).into_kind() {
            HirProjectionKind::Http => "http",
            HirProjectionKind::JsonRpc => "jsonrpc",
            HirProjectionKind::Rpc => "rpc",
        };
        properties.insert("hir_kind".into(), hir_kind.into());
        let compilation =
            CompilationBuilder::new("lint", resolved.files())?.build(&graph, &properties)?;
        let params = LintParams { compilation };
        let plugins = PluginSession::from_manifests(resolved.manifests());
        for name in &self.plugins {
            for diagnostic in LinterSession::spawn(name, &plugins)?.lint(&params)? {
                let (filename, source) = sources
                    .get(diagnostic.unit_id.as_str())
                    .map(|(file, source)| (file.as_ref(), *source))
                    .unwrap_or((&diagnostic.unit_id, ""));
                failed |= diagnostic.severity == Severity::Error || self.deny.is_some();
                DiagnosticDisplay::from_lint(filename, source, &diagnostic).print();
            }
        }
        if failed {
            Err(IdlcError::LintFailed)
        } else {
            Ok(())
        }
    }

    fn lint_fragment(source: &str) -> Result<DiagnosticBag, ParseError> {
        let mut bag = DiagnosticBag::new();
        match xidl_parser::parser::parser_text(source) {
            Ok(ast) => {
                AnnotationLintPass::all().run(&ast, &mut bag);
                Ok(bag)
            }
            Err(ParseError::Diagnostics(diagnostics)) => {
                bag.extend(diagnostics);
                Ok(bag)
            }
            Err(error) => Err(error),
        }
    }
}
