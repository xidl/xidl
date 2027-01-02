use super::SharedGenArgs;
use crate::cli::Cli;
use crate::driver::ArgsGenerate;
use crate::error::IdlcResult;
#[cfg(feature = "gen-openapi")]
use crate::targets::OPENAPI_VERSION_PROPERTY;
use crate::targets::Plugin;
use clap::{Args, CommandFactory, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub(in crate::cli) enum GenLang {
    #[command(name = "hir", hide = true)]
    Hir(FilesArgs),
    #[command(name = "rest-hir", alias = "rest_hir", hide = true)]
    RestHir(FilesArgs),
    #[command(name = "jsonrpc-hir", alias = "jsonrpc_hir", hide = true)]
    JsonRpcHir(FilesArgs),
    #[command(name = "typed-ast", alias = "typed_ast", hide = true)]
    TypedAst(FilesArgs),
    #[cfg(feature = "gen-rust")]
    #[command(name = "rust", alias = "rs")]
    Rust(ClientServerArgs),
    #[cfg(feature = "gen-rust-jsonrpc")]
    #[command(
        name = "rust-jsonrpc",
        alias = "rust_jsonrpc",
        alias = "rs-jsonrpc",
        alias = "rs_jsonrpc"
    )]
    RustJsonRpc(ClientServerArgs),
    #[cfg(feature = "gen-rust-axum")]
    #[command(
        name = "rust-axum",
        alias = "rust_axum",
        alias = "rs-axum",
        alias = "rs_axum",
        alias = "axum"
    )]
    RustAxum(ClientServerArgs),
    #[cfg(feature = "gen-typescript")]
    #[command(name = "typescript", alias = "ts")]
    Typescript(ClientServerArgs),
    #[cfg(feature = "gen-typescript-jsonrpc")]
    #[command(
        name = "typescript-jsonrpc",
        alias = "typescript_jsonrpc",
        alias = "ts-jsonrpc",
        alias = "ts_jsonrpc"
    )]
    TypescriptJsonRpc(ClientServerArgs),
    #[cfg(feature = "gen-typescript-rest")]
    #[command(
        name = "typescript-rest",
        alias = "typescript_rest",
        alias = "ts-rest",
        alias = "ts_rest"
    )]
    TypescriptRest(ClientServerArgs),
    #[cfg(feature = "gen-go")]
    #[command(name = "go", alias = "golang")]
    Go(ClientServerArgs),
    #[cfg(feature = "gen-go-rest")]
    #[command(name = "go-rest", alias = "go_rest")]
    GoRest(ClientServerArgs),
    #[cfg(feature = "gen-go-jsonrpc")]
    #[command(
        name = "go-jsonrpc",
        alias = "go_jsonrpc",
        alias = "golang-jsonrpc",
        alias = "golang_jsonrpc"
    )]
    GoJsonRpc(ClientServerArgs),
    #[cfg(feature = "gen-openapi")]
    #[command(name = "openapi")]
    Openapi(OpenApiArgs),
    #[cfg(feature = "gen-openrpc")]
    #[command(name = "openrpc", alias = "open-rpc")]
    Openrpc(FilesArgs),
    #[cfg(feature = "gen-mcp")]
    #[command(name = "mcp")]
    Mcp(FilesArgs),
    #[command(name = "version-map", alias = "version_map", hide = true)]
    VersionMap(FilesArgs),
    #[command(external_subcommand)]
    External(Vec<OsString>),
}

#[derive(Debug, Args)]
pub(in crate::cli) struct FilesArgs {
    pub(in crate::cli) files: Vec<PathBuf>,
}

/// Generates an OpenAPI JSON document for HTTP interfaces.
#[cfg(feature = "gen-openapi")]
#[derive(Debug, Args)]
pub(in crate::cli) struct OpenApiArgs {
    /// OpenAPI document version. `auto` keeps the generator's choice (OpenAPI
    /// 3.1, upgraded to 3.2 when the contract has streams); `3.1` forces an
    /// OpenAPI 3.1 document, where streams are rendered best-effort.
    #[arg(long = "version", value_name = "VERSION", default_value = "auto")]
    pub(in crate::cli) version: OpenApiVersion,
    pub(in crate::cli) files: Vec<PathBuf>,
}

/// Accepted `--version` values for the `openapi` target.
#[cfg(feature = "gen-openapi")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(in crate::cli) enum OpenApiVersion {
    /// Let the generator choose the document version.
    Auto,
    /// Force an OpenAPI 3.1 document.
    #[value(name = "3.1")]
    V31,
}

#[cfg(feature = "gen-openapi")]
impl OpenApiVersion {
    /// Generator property value, or `None` to keep the `auto` behaviour.
    fn property(self) -> Option<String> {
        match self {
            Self::Auto => None,
            Self::V31 => Some("3.1".to_string()),
        }
    }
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
#[derive(Debug, Args)]
pub(in crate::cli) struct ClientServerArgs {
    #[arg(long = "client", default_value_t = false)]
    pub(in crate::cli) client: bool,
    #[arg(long = "server", default_value_t = false)]
    pub(in crate::cli) server: bool,
    #[arg(long = "mock", default_value_t = false)]
    pub(in crate::cli) mock: bool,
    pub(in crate::cli) files: Vec<PathBuf>,
}

impl GenLang {
    pub(super) fn into_driver_args(self, shared: SharedGenArgs) -> IdlcResult<ArgsGenerate> {
        match self {
            Self::Hir(args) => Ok(shared.into_plain(Plugin::Hir, args.files)),
            Self::RestHir(args) => Ok(shared.into_plain(Plugin::RestHir, args.files)),
            Self::JsonRpcHir(args) => Ok(shared.into_plain(Plugin::JsonRpcHir, args.files)),
            Self::TypedAst(args) => Ok(shared.into_plain(Plugin::TypedAst, args.files)),
            #[cfg(feature = "gen-rust")]
            Self::Rust(args) => Ok(shared.into_client_server(Plugin::Rust, args)),
            #[cfg(feature = "gen-rust-jsonrpc")]
            Self::RustJsonRpc(args) => Ok(shared.into_client_server(Plugin::RustJsonRpc, args)),
            #[cfg(feature = "gen-rust-axum")]
            Self::RustAxum(args) => Ok(shared.into_client_server(Plugin::Axum, args)),
            #[cfg(feature = "gen-typescript")]
            Self::Typescript(args) => Ok(shared.into_client_server(Plugin::Typescript, args)),
            #[cfg(feature = "gen-typescript-jsonrpc")]
            Self::TypescriptJsonRpc(args) => {
                Ok(shared.into_client_server(Plugin::TypescriptJsonRpc, args))
            }
            #[cfg(feature = "gen-typescript-rest")]
            Self::TypescriptRest(args) => {
                Ok(shared.into_client_server(Plugin::TypescriptRest, args))
            }
            #[cfg(feature = "gen-go")]
            Self::Go(args) => Ok(shared.into_client_server(Plugin::Go, args)),
            #[cfg(feature = "gen-go-rest")]
            Self::GoRest(args) => Ok(shared.into_client_server(Plugin::GoRest, args)),
            #[cfg(feature = "gen-go-jsonrpc")]
            Self::GoJsonRpc(args) => Ok(shared.into_client_server(Plugin::GoJsonRpc, args)),
            #[cfg(feature = "gen-openapi")]
            Self::Openapi(args) => {
                let mut generate = shared.into_plain(Plugin::Openapi, args.files);
                if let Some(version) = args.version.property() {
                    generate = generate.with_target_option(OPENAPI_VERSION_PROPERTY, version);
                }
                Ok(generate)
            }
            #[cfg(feature = "gen-openrpc")]
            Self::Openrpc(args) => Ok(shared.into_plain(Plugin::Openrpc, args.files)),
            #[cfg(feature = "gen-mcp")]
            Self::Mcp(args) => Ok(shared.into_plain(Plugin::Mcp, args.files)),
            Self::VersionMap(args) => Ok(shared.into_plain(Plugin::VersionMap, args.files)),
            Self::External(values) => shared.into_external(values),
        }
    }

    pub(in crate::cli) fn help_command(&self) -> clap::Command {
        let usage = self.usage();
        let mut command = Cli::command();
        let Some(gen_cmd) = command.find_subcommand_mut("gen") else {
            return command;
        };
        let subcommand = match self {
            Self::Hir(_) => gen_cmd.find_subcommand_mut("hir"),
            Self::RestHir(_) => gen_cmd.find_subcommand_mut("rest-hir"),
            Self::JsonRpcHir(_) => gen_cmd.find_subcommand_mut("jsonrpc-hir"),
            Self::TypedAst(_) => gen_cmd.find_subcommand_mut("typed-ast"),
            #[cfg(feature = "gen-rust")]
            Self::Rust(_) => gen_cmd.find_subcommand_mut("rust"),
            #[cfg(feature = "gen-rust-jsonrpc")]
            Self::RustJsonRpc(_) => gen_cmd.find_subcommand_mut("rust-jsonrpc"),
            #[cfg(feature = "gen-rust-axum")]
            Self::RustAxum(_) => gen_cmd.find_subcommand_mut("rust-axum"),
            #[cfg(feature = "gen-typescript")]
            Self::Typescript(_) => gen_cmd.find_subcommand_mut("typescript"),
            #[cfg(feature = "gen-typescript-jsonrpc")]
            Self::TypescriptJsonRpc(_) => gen_cmd.find_subcommand_mut("typescript-jsonrpc"),
            #[cfg(feature = "gen-typescript-rest")]
            Self::TypescriptRest(_) => gen_cmd.find_subcommand_mut("typescript-rest"),
            #[cfg(feature = "gen-go")]
            Self::Go(_) => gen_cmd.find_subcommand_mut("go"),
            #[cfg(feature = "gen-go-rest")]
            Self::GoRest(_) => gen_cmd.find_subcommand_mut("go-rest"),
            #[cfg(feature = "gen-go-jsonrpc")]
            Self::GoJsonRpc(_) => gen_cmd.find_subcommand_mut("go-jsonrpc"),
            #[cfg(feature = "gen-openapi")]
            Self::Openapi(_) => gen_cmd.find_subcommand_mut("openapi"),
            #[cfg(feature = "gen-openrpc")]
            Self::Openrpc(_) => gen_cmd.find_subcommand_mut("openrpc"),
            #[cfg(feature = "gen-mcp")]
            Self::Mcp(_) => gen_cmd.find_subcommand_mut("mcp"),
            Self::VersionMap(_) => gen_cmd.find_subcommand_mut("version-map"),
            Self::External(_) => None,
        };
        if let Some(subcommand) = subcommand {
            subcommand.clone().override_usage(usage)
        } else {
            command
        }
    }

    fn usage(&self) -> &'static str {
        match self {
            Self::Hir(_) => "xidlc gen hir [FILES]...",
            Self::RestHir(_) => "xidlc gen rest-hir [FILES]...",
            Self::JsonRpcHir(_) => "xidlc gen jsonrpc-hir [FILES]...",
            Self::TypedAst(_) => "xidlc gen typed-ast [FILES]...",
            #[cfg(feature = "gen-rust")]
            Self::Rust(_) => "xidlc gen rust [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-rust-jsonrpc")]
            Self::RustJsonRpc(_) => "xidlc gen rust-jsonrpc [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-rust-axum")]
            Self::RustAxum(_) => "xidlc gen rust-axum [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-typescript")]
            Self::Typescript(_) => "xidlc gen typescript [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-typescript-jsonrpc")]
            Self::TypescriptJsonRpc(_) => "xidlc gen typescript-jsonrpc [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-typescript-rest")]
            Self::TypescriptRest(_) => "xidlc gen typescript-rest [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-go")]
            Self::Go(_) => "xidlc gen go [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-go-rest")]
            Self::GoRest(_) => "xidlc gen go-rest [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-go-jsonrpc")]
            Self::GoJsonRpc(_) => "xidlc gen go-jsonrpc [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-openapi")]
            Self::Openapi(_) => "xidlc gen openapi [OPTIONS] [FILES]...",
            #[cfg(feature = "gen-openrpc")]
            Self::Openrpc(_) => "xidlc gen openrpc [FILES]...",
            #[cfg(feature = "gen-mcp")]
            Self::Mcp(_) => "xidlc gen mcp [FILES]...",
            Self::VersionMap(_) => "xidlc gen version-map [FILES]...",
            Self::External(_) => "xidlc gen <lang> [FILES]...",
        }
    }
}
