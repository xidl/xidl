//! `xidlc gen` and `xidlc lint` use `[plugins]` path entries.
#![cfg(feature = "cli")]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Fixture {
    _root: tempfile::TempDir,
    library: PathBuf,
    plugin: PathBuf,
    path_dir: PathBuf,
    home: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("fixture");
        let library = root.path().join("library");
        let path_dir = root.path().join("path");
        let home = root.path().join("home");
        fs::create_dir_all(&library).expect("library dir");
        fs::create_dir_all(&path_dir).expect("path dir");
        let plugin = compile(&library, "billing-docs");
        fs::copy(
            &plugin,
            path_dir.join(format!("xidl-notes{}", env::consts::EXE_SUFFIX)),
        )
        .expect("copy path plugin");
        write_library(&library, &plugin, "billing");
        Self {
            _root: root,
            library,
            plugin,
            path_dir,
            home,
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_xidlc"))
            .current_dir(&self.library)
            .env("PATH", &self.path_dir)
            .env("XIDL_HOME", &self.home)
            .env("RUST_LOG", "error")
            .args(args)
            .output()
            .expect("run xidlc")
    }

    fn plugin_log(&self) -> String {
        fs::read_to_string(self.plugin.with_extension("log")).unwrap_or_default()
    }
}

fn compile(directory: &Path, name: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/manifest_plugins/fixture.rs");
    let executable = directory.join(format!("{name}{}", env::consts::EXE_SUFFIX));
    let built = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .arg("--edition=2024")
        .arg(source)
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

fn write_library(directory: &Path, executable: &Path, name: &str) {
    let file_name = executable
        .file_name()
        .and_then(|file_name| file_name.to_str())
        .expect("plugin file name");
    fs::write(directory.join("api.idl"), "struct Item { string name; };\n").expect("write idl");
    fs::write(
        directory.join("xidl.toml"),
        format!(
            "name = \"{name}\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n\n\
             [plugins]\ndocs = {{ path = \"{file_name}\" }}\n"
        ),
    )
    .expect("write manifest");
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn gen_uses_the_manifest_plugin_and_falls_back_for_other_targets() {
    let fixture = Fixture::new();
    let rust = fixture.run(&["gen", "--dry-run", "rust", "xidl.toml"]);
    assert!(rust.status.success(), "{}", stderr(&rust));
    assert!(
        fixture.plugin_log().is_empty(),
        "rust must not spawn the docs plugin: {}",
        fixture.plugin_log()
    );

    let docs = fixture.run(&["gen", "-o", "docs-out", "docs", "xidl.toml"]);
    assert!(docs.status.success(), "{}", stderr(&docs));
    let log = fixture.plugin_log();
    for method in ["get_engine_version", "get_properties", "generate"] {
        assert!(log.contains(&format!("billing-docs\t{method}")), "{log}");
    }
    assert_eq!(
        fs::read_to_string(fixture.library.join("docs-out/docs.txt")).expect("docs output"),
        "from-plugin\n"
    );

    let notes = fixture.run(&["gen", "-o", "notes-out", "notes", "xidl.toml"]);
    assert!(notes.status.success(), "{}", stderr(&notes));
    let notes_log = fs::read_to_string(
        fixture
            .path_dir
            .join(format!("xidl-notes{}", env::consts::EXE_SUFFIX))
            .with_extension("log"),
    )
    .expect("path plugin log");
    assert!(notes_log.contains("xidl-notes\tgenerate"), "{notes_log}");
    assert_eq!(
        fixture
            .plugin_log()
            .matches("billing-docs\tgenerate")
            .count(),
        1,
        "{}",
        fixture.plugin_log()
    );
}

#[test]
fn missing_plugin_reports_the_path_lookup() {
    let fixture = Fixture::new();
    let output = fixture.run(&["gen", "-o", "out", "missing", "xidl.toml"]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("cannot find plugin: missing"), "{err}");
    assert!(fixture.plugin_log().is_empty(), "{}", fixture.plugin_log());
}

#[test]
fn lint_uses_the_manifest_plugin() {
    let fixture = Fixture::new();
    let output = fixture.run(&["lint", "--plugin", "docs", "xidl.toml"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let log = fixture.plugin_log();
    assert!(log.contains("billing-docs\tget_engine_version"), "{log}");
    assert!(log.contains("billing-docs\tlint"), "{log}");

    let fallback = fixture.run(&["lint", "--plugin", "notes", "xidl.toml"]);
    assert!(fallback.status.success(), "{}", stderr(&fallback));
    let notes_log = fs::read_to_string(
        fixture
            .path_dir
            .join(format!("xidl-notes{}", env::consts::EXE_SUFFIX))
            .with_extension("log"),
    )
    .expect("path lint plugin log");
    assert!(notes_log.contains("xidl-notes\tlint"), "{notes_log}");
}

#[test]
fn missing_declared_local_plugin_does_not_fall_back_to_path() {
    let fixture = Fixture::new();
    fs::copy(
        &fixture.plugin,
        fixture
            .path_dir
            .join(format!("xidl-docs{}", env::consts::EXE_SUFFIX)),
    )
    .expect("install xidl-docs on PATH");
    fs::remove_file(&fixture.plugin).expect("remove declared local plugin");

    let output = fixture.run(&["gen", "-o", "out", "docs", "xidl.toml"]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("docs"), "{err}");
    assert!(err.contains("does not exist"), "{err}");
    assert!(
        !fixture
            .path_dir
            .join(format!("xidl-docs{}", env::consts::EXE_SUFFIX))
            .with_extension("log")
            .exists(),
        "PATH xidl-docs must not run when manifest declares docs"
    );
}

#[test]
fn conflicting_manifest_plugins_fail() {
    let root = tempfile::tempdir().expect("conflict fixture");
    let home = root.path().join("home");
    let left = root.path().join("left");
    let right = root.path().join("right");
    fs::create_dir_all(&left).expect("left");
    fs::create_dir_all(&right).expect("right");
    for (dir, name, path) in [
        (&left, "billing", "left-bin"),
        (&right, "other", "right-bin"),
    ] {
        fs::write(
            dir.join(format!("{name}.idl")),
            "struct Item { string name; };\n",
        )
        .expect("idl");
        fs::write(
            dir.join("xidl.toml"),
            format!(
                "name = \"{name}\"\nversion = \"1.0.0\"\nfiles = [\"{name}.idl\"]\n\n\
                 [plugins]\ndocs = {{ path = \"{path}\" }}\n"
            ),
        )
        .expect("manifest");
    }
    let out = root.path().join("out");
    let output = Command::new(env!("CARGO_BIN_EXE_xidlc"))
        .current_dir(root.path())
        .env("PATH", root.path())
        .env("XIDL_HOME", &home)
        .env("RUST_LOG", "error")
        .args([
            "gen",
            "-o",
            out.to_str().expect("utf-8"),
            "docs",
            left.join("xidl.toml").to_str().expect("utf-8"),
            right.join("xidl.toml").to_str().expect("utf-8"),
        ])
        .output()
        .expect("run xidlc");
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("plugins.docs"), "{err}");
    assert!(err.contains("conflicting"), "{err}");
}
