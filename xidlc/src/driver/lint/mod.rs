//! Compiler lint orchestration across fragment, full, and external plugin modes.

#[cfg(test)]
mod tests;

use super::compilation::CompilationBuilder;
use super::linter_session::LinterSession;
use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::{LintDiagnostic, LintParams};
use crate::library::{
    LibraryLoader, MOUNT_PROPERTY, PluginSession, ResolvedInputs, include_resolver,
};
use crate::targets::HIR_KIND_PROPERTY;
use crate::units::{ImportError, UnitGraph};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use xidl_parser::diagnostic::{Diagnostic, DiagnosticBag, Severity};
use xidl_parser::error::ParseError;
use xidl_parser::lint::AnnotationLintPass;
use xidl_parser::pipeline::{DiagnoseOptions, HirProjectionKind, Pipeline};

/// Configuration for a compiler lint run.
#[derive(Debug, Clone, Default)]
pub struct LintOptions {
    /// Treat warning diagnostics as lint failures.
    pub deny_warnings: bool,
    /// Run semantic, versioning, and protocol passes on complete contracts.
    pub full: bool,
    /// Explicit protocol rule set to validate (implies `full`).
    pub protocol: Option<HirProjectionKind>,
    /// External `xidl-<name>` linters to run in order after full checks.
    pub plugins: Vec<String>,
    /// IDL source files or library manifests to lint.
    pub files: Vec<PathBuf>,
}

impl LintOptions {
    fn hir_kind(&self) -> &'static str {
        match self.protocol.unwrap_or(HirProjectionKind::Rpc) {
            HirProjectionKind::Http => "http",
            HirProjectionKind::JsonRpc => "jsonrpc",
            HirProjectionKind::Rpc => "rpc",
        }
    }

    fn is_full(&self) -> bool {
        self.full || self.protocol.is_some() || !self.plugins.is_empty()
    }
}

/// One diagnostic or file-level error reported during linting.
#[derive(Debug)]
pub enum LintFinding {
    /// A built-in compiler diagnostic with its source filename and text.
    Compiler {
        /// Display path of the source file.
        filename: String,
        /// Full source text referenced by the diagnostic span.
        source: String,
        /// Compiler diagnostic produced by syntax, AST, HIR, or protocol passes.
        diagnostic: Diagnostic,
    },
    /// An external plugin diagnostic with its resolved source filename and text.
    Plugin {
        /// Display path or unit identifier for the diagnostic.
        filename: String,
        /// Full source text for the unit, or empty when unmapped.
        source: String,
        /// Diagnostic returned by an external `xidl-<name>` linter.
        diagnostic: LintDiagnostic,
    },
    /// A per-file error encountered while reading, parsing, or resolving an input.
    FileError {
        /// Display path of the failing input file.
        filename: String,
        /// Underlying compiler error for this file.
        error: IdlcError,
    },
}

impl LintFinding {
    /// Reports whether this finding fails the lint run under `deny_warnings`.
    pub fn is_failure(&self, deny_warnings: bool) -> bool {
        match self {
            Self::Compiler { diagnostic, .. } => {
                diagnostic.severity == Severity::Error || deny_warnings
            }
            Self::Plugin { diagnostic, .. } => {
                diagnostic.severity == Severity::Error || deny_warnings
            }
            Self::FileError { .. } => true,
        }
    }
}

/// Collected findings and pass/fail status from a [`LintDriver`] run.
#[derive(Debug, Default)]
pub struct LintOutcome {
    findings: Vec<LintFinding>,
    failed: bool,
}

impl LintOutcome {
    /// Returns all findings emitted in execution order.
    pub fn findings(&self) -> &[LintFinding] {
        &self.findings
    }

    /// Returns `true` when any finding failed the lint policy.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Converts this outcome into `Ok(())` or [`IdlcError::LintFailed`].
    pub fn into_result(self) -> IdlcResult<()> {
        if self.failed {
            Err(IdlcError::LintFailed)
        } else {
            Ok(())
        }
    }
}

/// Observer receiving findings as [`LintDriver`] processes inputs.
pub trait LintReporter {
    /// Handles one finding as soon as it is produced.
    fn on_finding(&mut self, finding: &LintFinding);
}

impl<F: FnMut(&LintFinding)> LintReporter for F {
    fn on_finding(&mut self, finding: &LintFinding) {
        self(finding);
    }
}

struct NoopLintReporter;

impl LintReporter for NoopLintReporter {
    fn on_finding(&mut self, _finding: &LintFinding) {}
}

/// Orchestrates fragment, full, and plugin-backed lint runs.
pub struct LintDriver {
    options: LintOptions,
}

impl LintDriver {
    /// Creates a lint driver for the supplied `options`.
    pub fn new(options: LintOptions) -> Self {
        Self { options }
    }

    /// Runs the configured lint passes and returns all findings.
    pub fn run(&self) -> IdlcResult<LintOutcome> {
        self.run_with_reporter(NoopLintReporter)
    }

    /// Runs the configured lint passes, streaming each finding to `reporter`.
    pub fn run_with_reporter<R: LintReporter>(&self, mut reporter: R) -> IdlcResult<LintOutcome> {
        let mut run = LintRun {
            options: &self.options,
            outcome: LintOutcome::default(),
            reporter: &mut reporter,
        };
        if self.options.is_full() {
            run.lint_full()?;
        } else {
            run.lint_fragments();
        }
        Ok(run.outcome)
    }

    /// Runs syntax and annotation lint passes on an in-memory IDL fragment.
    pub fn lint_fragment(source: &str) -> Result<DiagnosticBag, ParseError> {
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

struct LintRun<'a, R: LintReporter> {
    options: &'a LintOptions,
    outcome: LintOutcome,
    reporter: &'a mut R,
}

impl<R: LintReporter> LintRun<'_, R> {
    fn record(&mut self, finding: LintFinding) {
        self.reporter.on_finding(&finding);
        self.outcome.failed |= finding.is_failure(self.options.deny_warnings);
        self.outcome.findings.push(finding);
    }

    fn record_compiler_diagnostics(
        &mut self,
        filename: &str,
        source: &str,
        diagnostics: impl IntoIterator<Item = Diagnostic>,
    ) {
        for diagnostic in diagnostics {
            self.record(LintFinding::Compiler {
                filename: filename.to_owned(),
                source: source.to_owned(),
                diagnostic,
            });
        }
    }

    fn lint_fragments(&mut self) {
        for file in &self.options.files {
            let filename = file.display().to_string();
            match self.lint_fragment_file(file) {
                Ok((source, diagnostics)) => {
                    self.record_compiler_diagnostics(
                        &filename,
                        &source,
                        diagnostics.as_slice().iter().cloned(),
                    );
                }
                Err(error) => {
                    self.record(LintFinding::FileError { filename, error });
                }
            }
        }
    }

    fn lint_fragment_file(&self, file: &Path) -> IdlcResult<(String, DiagnosticBag)> {
        let source = std::fs::read_to_string(file)?;
        let bag = LintDriver::lint_fragment(&source)?;
        Ok((source, bag))
    }

    fn lint_graph(&mut self, resolved: &ResolvedInputs) -> IdlcResult<UnitGraph> {
        match UnitGraph::from_inputs(resolved) {
            Ok(graph) => Ok(graph),
            Err(ImportError::Diagnostics {
                path,
                source,
                diagnostics,
            }) => {
                let filename = path.to_string_lossy().into_owned();
                self.record_compiler_diagnostics(&filename, &source, diagnostics);
                self.outcome.failed = true;
                Err(IdlcError::LintFailed)
            }
            Err(err) => Err(err.into()),
        }
    }

    fn lint_full(&mut self) -> IdlcResult<()> {
        let resolved = LibraryLoader::new().resolve(&self.options.files)?;
        resolved.check_compiler()?;
        let graph = match self.lint_graph(&resolved) {
            Ok(graph) => graph,
            Err(IdlcError::LintFailed) => return Ok(()),
            Err(err) if self.options.plugins.is_empty() => {
                let filename = Self::failing_filename(&err, resolved.files());
                self.record(LintFinding::FileError {
                    filename,
                    error: err,
                });
                return Ok(());
            }
            Err(err) => return Err(err),
        };
        let mut resolver = include_resolver(resolved.mounts());
        let mut invalid = false;
        let mut sources = HashMap::new();
        for unit in graph.units() {
            let mut diagnose_options =
                DiagnoseOptions::new(unit.file()).with_integer_imports(graph.integer_imports(unit));
            diagnose_options.struct_fields = graph.struct_fields(unit);
            if let Some(protocol) = self.options.protocol {
                diagnose_options = diagnose_options.with_protocol(protocol);
            }
            let diagnostics = Pipeline::diagnose_typed_ast(
                unit.typed_ast().clone(),
                diagnose_options,
                &mut *resolver,
            );
            let filename = unit.file().to_string_lossy().into_owned();
            invalid |= diagnostics.has_errors();
            self.record_compiler_diagnostics(
                &filename,
                unit.source(),
                diagnostics.as_slice().iter().cloned(),
            );
            sources.insert(unit.prefix(), (filename, unit.source()));
        }
        if invalid {
            self.outcome.failed = true;
            return Ok(());
        }
        if self.options.plugins.is_empty() {
            return Ok(());
        }

        self.run_plugins(&resolved, &graph, &sources)
    }

    fn run_plugins(
        &mut self,
        resolved: &ResolvedInputs,
        graph: &UnitGraph,
        sources: &HashMap<&str, (String, &str)>,
    ) -> IdlcResult<()> {
        let mut properties = HashMap::new();
        if !resolved.mounts().is_empty() {
            properties.insert(MOUNT_PROPERTY.to_owned(), resolved.mount_property());
        }
        properties.insert(HIR_KIND_PROPERTY.into(), self.options.hir_kind().into());
        let compilation =
            CompilationBuilder::new("lint", resolved.files())?.build(graph, &properties)?;
        let params = LintParams { compilation };
        let plugins =
            PluginSession::from_manifests_locked(resolved.manifests(), resolved.is_locked());
        for name in &self.options.plugins {
            for diagnostic in LinterSession::spawn(name, &plugins)?.lint(&params)? {
                let (filename, source) = match sources.get(diagnostic.unit_id.as_str()) {
                    Some((file, source)) => (file.clone(), (*source).to_owned()),
                    None => (diagnostic.unit_id.clone(), String::new()),
                };
                self.record(LintFinding::Plugin {
                    filename,
                    source,
                    diagnostic,
                });
            }
        }
        Ok(())
    }

    fn failing_filename(error: &IdlcError, fallback: &[PathBuf]) -> String {
        if let IdlcError::Import(import_error) = error {
            match import_error {
                ImportError::Io { path, .. }
                | ImportError::Parse { path, .. }
                | ImportError::Diagnostics { path, .. } => return path.display().to_string(),
                ImportError::InvalidPath { importer, .. }
                | ImportError::Unresolved { importer, .. }
                | ImportError::Unquoted { importer, .. }
                | ImportError::MissingVersion { importer, .. }
                | ImportError::UnknownVersion { importer, .. }
                | ImportError::UnexpectedVersion { importer, .. }
                | ImportError::UnknownType { importer, .. } => {
                    return importer.display().to_string();
                }
                ImportError::PrefixConflict { second: path, .. }
                | ImportError::UnitAliased { file: path, .. } => {
                    return path.display().to_string();
                }
                ImportError::Cycle { chain } => {
                    if let Some(first) = chain.first() {
                        return first.display().to_string();
                    }
                }
            }
        }
        fallback
            .first()
            .map(|path| path.display().to_string())
            .unwrap_or_default()
    }
}
