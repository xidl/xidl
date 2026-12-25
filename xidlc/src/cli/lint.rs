use std::path::PathBuf;

use clap::{Args, ValueEnum};
use xidl_parser::pipeline::HirProjectionKind;

use crate::diagnostic::DiagnosticDisplay;
use crate::driver::{LintDriver, LintFinding, LintOptions};
use crate::error::IdlcResult;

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
        let options = self.into_options();
        LintDriver::new(options)
            .run_with_reporter(Self::print_finding)?
            .into_result()
    }

    fn into_options(self) -> LintOptions {
        LintOptions {
            deny_warnings: matches!(self.deny, Some(Deny::Warnings)),
            full: self.full,
            protocol: self.protocol.map(LintProtocol::into_kind),
            plugins: self.plugins,
            files: self.files,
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
            } => DiagnosticDisplay::from_lint(filename, source, diagnostic).print(),
            LintFinding::FileError { filename, error } => {
                eprintln!("{filename}: {error}");
            }
        }
    }
}
