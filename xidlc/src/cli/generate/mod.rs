mod lang;

use crate::driver::{ArgsGenerate, ManifestGenerate};
use crate::error::{IdlcError, IdlcResult};
use crate::targets::Plugin;
use clap::Args;
pub(super) use lang::{ClientServerArgs, FilesArgs, GenLang};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Args)]
pub(super) struct ArgsGen {
    /// Output directory (or base directory override for `xidl.toml` relative `out_dir`s).
    #[arg(long = "out-dir", short = 'o', global = true)]
    pub(super) out_dir: Option<String>,
    #[arg(long = "dry-run", default_value_t = false, global = true)]
    pub(super) dry_run: bool,
    /// Require an up-to-date `xidl.lock` for remote dependencies and plugins.
    #[arg(long = "locked", default_value_t = false, global = true)]
    pub(super) locked: bool,
    /// Generate only this API version (version enum member name or value).
    #[arg(
        long = "api-version",
        value_name = "VERSION",
        conflicts_with = "api_versions",
        global = true
    )]
    pub(super) api_version: Option<String>,
    /// Generate these API versions, comma separated, or `*` for every version.
    #[arg(long = "api-versions", value_name = "VERSIONS", global = true)]
    pub(super) api_versions: Option<String>,
    /// Path to `xidl.toml` or its directory when running `[[generate]]` targets.
    #[arg(long = "manifest", short = 'm', value_name = "PATH")]
    pub(super) manifest: Option<PathBuf>,
    /// Only run matching `[[generate]]` targets from `xidl.toml` (repeatable).
    #[arg(long = "target", value_name = "TARGET")]
    pub(super) targets: Vec<String>,
    #[command(subcommand)]
    pub(super) lang: Option<GenLang>,
}

#[derive(Debug)]
pub(super) struct SharedGenArgs {
    out_dir: String,
    dry_run: bool,
    api_version: Option<String>,
    api_versions: Option<String>,
}

#[derive(Debug)]
pub(super) enum GenPlan {
    Single {
        args: ArgsGenerate,
        help_command: Box<clap::Command>,
        locked: bool,
    },
    Manifest(ManifestGenerate),
}

impl ArgsGen {
    pub(super) fn into_plan(self) -> IdlcResult<GenPlan> {
        match self.lang {
            Some(lang) => {
                if self.manifest.is_some() {
                    return Err(IdlcError::fmt(
                        "cli gen: `--manifest` cannot be combined with a `<lang>` subcommand; \
                         pass the manifest path as a positional input instead",
                    ));
                }
                if !self.targets.is_empty() {
                    return Err(IdlcError::fmt(
                        "cli gen: `--target` can only be used in manifest mode without a \
                         `<lang>` subcommand",
                    ));
                }
                let help_command = lang.help_command();
                let shared = SharedGenArgs {
                    out_dir: self.out_dir.unwrap_or_else(|| ".".to_string()),
                    dry_run: self.dry_run,
                    api_version: self.api_version,
                    api_versions: self.api_versions,
                };
                Ok(GenPlan::Single {
                    args: lang.into_driver_args(shared)?,
                    help_command: Box::new(help_command),
                    locked: self.locked,
                })
            }
            None => {
                let manifest = self.manifest.unwrap_or_else(|| PathBuf::from("."));
                let request = ManifestGenerate::new(manifest)
                    .with_out_dir(self.out_dir.map(PathBuf::from))
                    .with_dry_run(self.dry_run)
                    .with_locked(self.locked)
                    .with_targets(self.targets)
                    .with_api_version(self.api_version)
                    .with_api_versions(self.api_versions);
                Ok(GenPlan::Manifest(request))
            }
        }
    }
}

impl SharedGenArgs {
    pub(super) fn into_plain(self, plugin: Plugin, files: Vec<PathBuf>) -> ArgsGenerate {
        ArgsGenerate::new(plugin.canonical_name(), self.out_dir, files)
            .with_dry_run(self.dry_run)
            .with_api_version(self.api_version)
            .with_api_versions(self.api_versions)
    }

    #[cfg(any(
        feature = "gen-rust",
        feature = "gen-rust-jsonrpc",
        feature = "gen-rust-axum",
        feature = "gen-typescript",
        feature = "gen-typescript-jsonrpc",
        feature = "gen-typescript-rest",
        feature = "gen-go",
        feature = "gen-go-rest",
        feature = "gen-go-jsonrpc",
    ))]
    pub(super) fn into_client_server(self, plugin: Plugin, args: ClientServerArgs) -> ArgsGenerate {
        let (client, server) = if !args.client && !args.server {
            plugin.default_client_server()
        } else {
            (args.client, args.server)
        };
        ArgsGenerate::new(plugin.canonical_name(), self.out_dir, args.files)
            .with_client(client)
            .with_server(server)
            .with_mock(args.mock)
            .with_dry_run(self.dry_run)
            .with_api_version(self.api_version)
            .with_api_versions(self.api_versions)
    }

    pub(super) fn into_external(self, values: Vec<OsString>) -> IdlcResult<ArgsGenerate> {
        let mut values = values.into_iter();
        let Some(lang) = values.next() else {
            return Err(IdlcError::fmt("missing generator language"));
        };
        let Some(lang) = lang.to_str() else {
            return Err(IdlcError::fmt("invalid utf-8 generator language"));
        };
        let files = values.map(PathBuf::from).collect::<Vec<_>>();
        Ok(self.into_plain(Plugin::from_name(lang), files))
    }
}
