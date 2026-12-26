use super::*;
use std::path::PathBuf;

impl Cli {
    /// Executes the selected compiler command and preserves its exit contract.
    pub fn run(self) -> CliResult<()> {
        match self.command {
            Command::Lint(args) => args.execute(),
            Command::Gen(args) => match args.into_plan()? {
                generate::GenPlan::Single {
                    args,
                    mut help_command,
                    locked,
                } => {
                    if args.files.is_empty() {
                        help_command.print_help()?;
                        println!();
                        return Ok(());
                    }
                    let manifests = crate::library::LibraryLoader::new().discover(&args.files)?;
                    if switch_toolchain(&manifests)? == ToolchainAction::Delegated {
                        return Ok(());
                    }
                    let resolved = crate::library::LibraryLoader::new()
                        .with_locked(locked)
                        .resolve(&args.files)?;
                    driver::Driver::run_resolved(args, resolved)?;
                    Ok(())
                }
                generate::GenPlan::Manifest(request) => {
                    let loaded = crate::library::LoadedManifest::require(&request.manifest)?;
                    if switch_toolchain(std::slice::from_ref(&loaded))?
                        == ToolchainAction::Delegated
                    {
                        return Ok(());
                    }
                    driver::Driver::run_manifest_loaded(request, loaded)?;
                    Ok(())
                }
            },
            Command::Lock(args) => args.execute(),
            Command::Version(args) => args.execute(),
            Command::Fmt(args) => args.execute(),
            Command::Import(args) => {
                let out_dir = PathBuf::from(&args.out_dir);
                if !out_dir.exists() {
                    std::fs::create_dir_all(&out_dir)?;
                }
                match args.lang {
                    ImportLang::Openapi(files_args) => {
                        for file in files_args.files {
                            crate::import::openapi::import_openapi(&file, &out_dir)?;
                        }
                    }
                }
                Ok(())
            }
        }
    }
}
