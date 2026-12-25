//! Driver coverage for a `[plugins]` path that is not named `xidl-<target>`.

use super::super::{ArgsGenerate, Driver};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn compile_plugin(directory: &Path) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/manifest_plugins/fixture.rs");
    let executable = directory.join(format!("billing-docs{}", std::env::consts::EXE_SUFFIX));
    let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .arg("--edition=2024")
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("run rustc");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    executable
}

fn library(directory: &Path, executable: &Path) -> PathBuf {
    let name = executable
        .file_name()
        .and_then(|name| name.to_str())
        .expect("plugin file name");
    fs::write(directory.join("api.idl"), "struct Item { string name; };\n").expect("write idl");
    fs::write(
        directory.join("xidl.toml"),
        format!(
            "name = \"billing\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n\n\
             [plugins]\ndocs = {{ path = \"{name}\" }}\n"
        ),
    )
    .expect("write manifest");
    directory.join("xidl.toml")
}

fn generate(
    lang: &str,
    manifest: &Path,
    out_dir: &Path,
    dry_run: bool,
) -> crate::error::IdlcResult<()> {
    Driver::run(ArgsGenerate {
        lang: lang.to_string(),
        out_dir: out_dir.display().to_string(),
        client: false,
        server: true,
        dry_run,
        mock: false,
        api_version: None,
        api_versions: None,
        target_props: Default::default(),
        files: vec![manifest.to_path_buf()],
    })
}

#[test]
fn manifest_path_plugin_runs_for_its_target_only() {
    let directory = tempfile::tempdir().expect("plugin fixture");
    let executable = compile_plugin(directory.path());
    let manifest = library(directory.path(), &executable);
    let log = executable.with_extension("log");
    let rust_out = directory.path().join("rust-out");

    generate("rust", &manifest, &rust_out, true).expect("built-in rust generation");
    assert!(
        !log.exists(),
        "rust generation must not spawn the docs plugin"
    );

    let docs_out = directory.path().join("docs-out");
    generate("docs", &manifest, &docs_out, false).expect("manifest docs plugin");
    let recorded = fs::read_to_string(&log).expect("plugin log");
    for method in ["get_engine_version", "get_properties", "generate"] {
        assert!(
            recorded.contains(&format!("billing-docs\t{method}")),
            "{recorded}"
        );
    }
    assert_eq!(
        fs::read_to_string(docs_out.join("docs.txt")).expect("generated file"),
        "from-plugin\n"
    );

    let missing = generate(
        "notes-not-on-path",
        &manifest,
        &directory.path().join("missing-out"),
        true,
    )
    .expect_err("undeclared plugin falls back to PATH");
    assert!(
        matches!(
            &missing,
            crate::error::IdlcError::Rpc(msg) if msg.contains("cannot find plugin: notes-not-on-path")
        ),
        "{missing:?}"
    );
    let recorded = fs::read_to_string(&log).expect("plugin log");
    assert_eq!(
        recorded.matches("billing-docs\tgenerate").count(),
        1,
        "{recorded}"
    );
}
