use std::process::ExitCode;

fn main() -> ExitCode {
    use clap::Parser;
    use xidlc::cli::{Cli, CliError};
    use xidlc::diagnostic::{MietteDiagnostic, TreeSitterMietteHighlighter};
    use xidlc::error::{DiagnosticListError, IdlcError};
    if let Err(err) = miette::set_hook(Box::new(|_| {
        Box::new(
            miette::MietteHandlerOpts::new()
                .with_syntax_highlighting(TreeSitterMietteHighlighter::new_idl())
                .build(),
        )
    })) {
        eprintln!("xidlc cli: failed to install miette diagnostic hook: {err}");
        return ExitCode::from(1);
    }

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    match Cli::parse().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Exit { code, message }) => {
            if let Some(message) = message {
                eprintln!("{message}");
            }
            ExitCode::from(code)
        }
        Err(CliError::Idlc(err)) => match *err {
            IdlcError::LintFailed => ExitCode::from(1),
            IdlcError::Diagnostics(DiagnosticListError { diagnostics }) => {
                for (index, diagnostic) in diagnostics.into_iter().enumerate() {
                    if index > 0 {
                        eprintln!();
                    }
                    let report = MietteDiagnostic::from(diagnostic).into_report();
                    eprintln!("{report:?}");
                }
                ExitCode::from(1)
            }
            other => {
                tracing::error!("idlc: {other}");
                ExitCode::from(1)
            }
        },
    }
}
