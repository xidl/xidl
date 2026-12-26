//! End-to-end CLI tests for `xidlc fmt --check` and `xidlc lint --format`.
#![cfg(feature = "cli")]

mod fmt;
mod lint;

use std::path::Path;
use std::process::{Command, Output};

pub(crate) type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

pub(crate) fn run_xidlc(cwd: &Path, args: &[&str]) -> TestResult<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_xidlc"))
        .current_dir(cwd)
        .args(args)
        .output()?)
}
