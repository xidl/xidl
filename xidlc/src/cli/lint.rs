use std::path::PathBuf;

use clap::{Args, ValueEnum};
use xidl_parser::pipeline::HirProjectionKind;

use super::{CliResult, ToolchainAction, switch_toolchain};
use crate::diagnostic::{
    DiagnosticDisplay, DiagnosticRecord, DiagnosticReport, ExternalDiagnostic,
};
use crate::driver::{LintDriver, LintFinding, LintOptions};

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
    /// Output format for lint diagnostics.
    #[arg(long, value_enum, default_value_t = LintFormat::Text)]
    pub(super) format: LintFormat,
    /// IDL source files to check.
    #[arg(required = true, num_args = 1..)]
    files: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(super) enum LintFormat {
    Text,
    Json,
    Sarif,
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
    pub(super) fn execute(self) -> CliResult<()> {
        let manifests = crate::library::LibraryLoader::new().discover(&self.files)?;
        if switch_toolchain(&manifests)? == ToolchainAction::Delegated {
            return Ok(());
        }
        let format = self.format;
        let options = self.into_options();
        match format {
            LintFormat::Text => {
                LintDriver::new(options)
                    .run_with_reporter(Self::print_finding)?
                    .into_result()?;
            }
            LintFormat::Json => {
                let outcome = LintDriver::new(options).run()?;
                let rendered = Self::build_report(outcome.findings()).to_json_pretty()?;
                println!("{rendered}");
                outcome.into_result()?;
            }
            LintFormat::Sarif => {
                let outcome = LintDriver::new(options).run()?;
                let rendered = Self::build_report(outcome.findings()).to_sarif_pretty()?;
                println!("{rendered}");
                outcome.into_result()?;
            }
        }
        Ok(())
    }

    pub(super) fn into_options(self) -> LintOptions {
        LintOptions {
            deny_warnings: matches!(self.deny, Some(Deny::Warnings)),
            full: self.full,
            protocol: self.protocol.map(LintProtocol::into_kind),
            plugins: self.plugins,
            files: self.files,
        }
    }

    fn build_report(findings: &[LintFinding]) -> DiagnosticReport {
        let mut report = DiagnosticReport::new();
        for finding in findings {
            report.push(Self::finding_to_record(finding));
        }
        report
    }

    fn finding_to_record(finding: &LintFinding) -> DiagnosticRecord {
        match finding {
            LintFinding::Compiler {
                filename,
                source,
                diagnostic,
            } => DiagnosticRecord::from_compiler(filename, source, diagnostic),
            LintFinding::Plugin {
                filename,
                source,
                diagnostic,
            } => DiagnosticRecord::from_external(
                filename,
                source,
                ExternalDiagnostic {
                    code: &diagnostic.code,
                    severity: diagnostic.severity,
                    message: &diagnostic.message,
                    span: diagnostic.span.as_ref(),
                    location: diagnostic.location.as_deref(),
                    suggestion: diagnostic.suggestion.as_deref(),
                },
            ),
            LintFinding::FileError { filename, error } => {
                DiagnosticRecord::from_file_error(filename, error.to_string())
            }
        }
    }

    fn print_finding(finding: &LintFinding) {
        match finding {
            LintFinding::Compiler {
                filename,
                source,
                diagnostic,
            } => DiagnosticDisplay::new(filename, source, diagnostic).print(),
            LintFinding::Plugin {
                filename,
                source,
                diagnostic,
            } => DiagnosticDisplay::from_external(
                filename,
                source,
                ExternalDiagnostic {
                    code: &diagnostic.code,
                    severity: diagnostic.severity,
                    message: &diagnostic.message,
                    span: diagnostic.span.as_ref(),
                    location: diagnostic.location.as_deref(),
                    suggestion: diagnostic.suggestion.as_deref(),
                },
            )
            .print(),
            LintFinding::FileError { filename, error } => {
                eprintln!("{filename}: {error}");
            }
        }
    }
}
