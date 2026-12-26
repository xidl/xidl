use super::{CliError, CliResult};
use crate::error::IdlcResult;
use clap::Args;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(super) enum FormatLang {
    Idl,
    #[value(aliases = ["rs"])]
    Rust,
}

/// CLI arguments for `xidlc fmt`.
#[derive(Debug, Args)]
pub struct ArgsFormat {
    /// Source language to format.
    #[arg(long = "lang", short = 'l', value_enum, default_value_t = FormatLang::Idl)]
    pub(super) lang: FormatLang,
    /// Format inplace.
    #[arg(long, short = 'i')]
    pub(super) inplace: bool,
    /// Check whether files are formatted without modifying them.
    #[arg(long, default_value_t = false, conflicts_with = "inplace")]
    pub(super) check: bool,
    /// Input files to format or check.
    #[arg(required = true)]
    pub(super) files: Vec<PathBuf>,
}

impl ArgsFormat {
    /// Formats input files or checks whether they match canonical formatting.
    pub fn execute(self) -> CliResult<()> {
        let mut unformatted = false;
        for file in &self.files {
            let source = std::fs::read_to_string(file)?;
            let formatted = self.format_source(file, &source)?;

            if self.check {
                if formatted != source {
                    eprintln!("Would reformat {}", file.display());
                    unformatted = true;
                }
            } else if self.inplace {
                std::fs::write(file, formatted)?;
            } else {
                print!("{formatted}");
            }
        }

        if unformatted {
            return Err(CliError::exit(1, None));
        }

        Ok(())
    }

    fn format_source(&self, file: &Path, source: &str) -> IdlcResult<String> {
        match self.lang {
            FormatLang::Idl => {
                crate::fmt::format_idl_source_with_name(source, file.to_string_lossy().as_ref())
            }
            FormatLang::Rust => crate::fmt::format_rust_source(source),
        }
    }
}
