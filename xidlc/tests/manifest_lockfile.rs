//! End-to-end CLI tests for `xidlc lock`, `xidlc lock --check`,
//! `xidlc lock --update`, and `xidlc gen --locked`.
#![cfg(all(feature = "cli", feature = "gen-rust"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use xidlc::library::{LOCK_FILE_NAME, LOCK_SCHEMA_VERSION, Lockfile};

struct GitRepo {
    path: PathBuf,
}

impl GitRepo {
    fn init(path: PathBuf) -> Self {
        fs::create_dir_all(&path).expect("create git repo dir");
        Self::git(&path, &["init", "--quiet"]);
        Self::git(&path, &["config", "user.email", "test@example.com"]);
        Self::git(&path, &["config", "user.name", "XIDL Test"]);
        Self::git(&path, &["config", "commit.gpgsign", "false"]);
        Self::git(&path, &["config", "tag.gpgsign", "false"]);
        Self { path }
    }

    fn commit_file(&self, name: &str, content: &str, message: &str) -> String {
        fs::write(self.path.join(name), content).expect("write repo file");
        Self::git(&self.path, &["add", name]);
        Self::git(&self.path, &["commit", "--quiet", "-m", message]);
        Self::git(&self.path, &["rev-parse", "HEAD"])
            .trim()
            .to_string()
    }

    fn tag(&self, tag: &str) {
        Self::git(&self.path, &["tag", "--no-sign", "-f", tag]);
    }

    fn toml_src(&self) -> String {
        self.path.to_string_lossy().replace('\\', "/")
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let null_config = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let output = Command::new("git")
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", null_config)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

struct CliRunner {
    cwd: PathBuf,
    home: PathBuf,
}

impl CliRunner {
    fn new(cwd: PathBuf, home: PathBuf) -> Self {
        Self { cwd, home }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_xidlc"))
            .current_dir(&self.cwd)
            .env("XIDL_HOME", &self.home)
            .env("RUST_LOG", "error")
            .args(args)
            .output()
            .expect("run xidlc")
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }
}

#[test]
fn cli_lock_check_update_and_gen_locked_pin_exact_git_commit() {
    let root = tempfile::tempdir().expect("temp root");
    let home = root.path().join("home");
    let repo = GitRepo::init(root.path().join("timestamp-repo"));
    let commit_v1 = repo.commit_file("lib.idl", "struct Stamp { int32 v1_epoch; };\n", "v1");
    repo.tag("v1.0.0");

    let local_dep = root.path().join("local-dep");
    fs::create_dir_all(&local_dep).expect("local dep");
    fs::write(local_dep.join("local.idl"), "struct Local { int32 id; };\n").expect("local idl");

    let project = root.path().join("project");
    fs::create_dir_all(&project).expect("project dir");
    fs::write(
        project.join("api.idl"),
        "#include \"timestamp/lib.idl\"\n#include \"local/local.idl\"\n\
         struct Envelope { Stamp stamp; Local local; };\n",
    )
    .expect("write api.idl");

    let repo_src = repo.toml_src();
    let write_manifest = |tag: &str| {
        fs::write(
            project.join("xidl.toml"),
            format!(
                "name = \"project\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n\n\
                 [dependencies]\n\
                 \"timestamp\" = {{ src = \"{repo_src}\", tag = \"{tag}\" }}\n\
                 \"local\" = {{ path = \"../local-dep\" }}\n"
            ),
        )
        .expect("write xidl.toml");
    };
    write_manifest("v1.0.0");
    let cli = CliRunner::new(project.clone(), home.clone());

    // Before locking: --locked and lock --check must fail with clear reasons.
    let gen_missing = cli.run(&["gen", "--locked", "--dry-run", "rust", "."]);
    assert!(!gen_missing.status.success());
    let missing_err = CliRunner::stderr(&gen_missing);
    assert!(
        missing_err.contains("xidl.lock")
            && missing_err.contains("missing")
            && missing_err.contains("--locked"),
        "{missing_err}"
    );

    let check_missing = cli.run(&["lock", "--check"]);
    assert_eq!(check_missing.status.code(), Some(1));
    assert!(
        CliRunner::stderr(&check_missing).contains("missing"),
        "{}",
        CliRunner::stderr(&check_missing)
    );

    // `xidlc lock` creates xidl.lock with commit_v1 and ignores path deps.
    let locked = cli.run(&["lock"]);
    assert!(locked.status.success(), "{}", CliRunner::stderr(&locked));

    let lockfile = Lockfile::load(&project.join(LOCK_FILE_NAME)).expect("load lockfile");
    assert_eq!(lockfile.version(), LOCK_SCHEMA_VERSION);
    assert_eq!(lockfile.dependencies().len(), 1);
    assert_eq!(
        lockfile
            .dependency("timestamp")
            .expect("timestamp")
            .commit(),
        commit_v1
    );
    assert!(lockfile.dependency("local").is_none());

    let check_ok = cli.run(&["lock", "--check", "xidl.toml"]);
    assert!(
        check_ok.status.success(),
        "{}",
        CliRunner::stderr(&check_ok)
    );

    // Move upstream tag v1.0.0 to commit_v2 and wipe cache.
    let commit_v2 = repo.commit_file("lib.idl", "struct Stamp { int32 v2_epoch; };\n", "v2");
    repo.tag("v1.0.0");
    assert_ne!(commit_v1, commit_v2);
    if home.exists() {
        fs::remove_dir_all(&home).expect("clear cache");
    }

    // `xidlc gen --locked` still materializes commit_v1, not the moved tag.
    let out_v1 = root.path().join("out-v1");
    let gen_v1 = cli.run(&[
        "gen",
        "--locked",
        "-o",
        out_v1.to_str().expect("utf8"),
        "rust",
        ".",
    ]);
    assert!(gen_v1.status.success(), "{}", CliRunner::stderr(&gen_v1));
    let rendered_v1 = fs::read_to_string(out_v1.join("api.rs")).expect("read api.rs");
    assert!(rendered_v1.contains("v1_epoch"), "{rendered_v1}");
    assert!(!rendered_v1.contains("v2_epoch"), "{rendered_v1}");

    // `xidlc lock --update` advances the locked commit for moved tag v1.0.0.
    let updated = cli.run(&["lock", "--update", "xidl.toml"]);
    assert!(updated.status.success(), "{}", CliRunner::stderr(&updated));
    let lockfile = Lockfile::load(&project.join(LOCK_FILE_NAME)).expect("reload lockfile");
    assert_eq!(
        lockfile
            .dependency("timestamp")
            .expect("timestamp")
            .commit(),
        commit_v2
    );

    let out_v2 = root.path().join("out-v2");
    let gen_v2 = cli.run(&[
        "gen",
        "--locked",
        "-o",
        out_v2.to_str().expect("utf8"),
        "rust",
        ".",
    ]);
    assert!(gen_v2.status.success(), "{}", CliRunner::stderr(&gen_v2));
    let rendered_v2 = fs::read_to_string(out_v2.join("api.rs")).expect("read api.rs");
    assert!(rendered_v2.contains("v2_epoch"), "{rendered_v2}");

    // Changing xidl.toml causes `xidlc lock --check` and `xidlc gen --locked` to fail.
    write_manifest("v2.0.0");
    let check_drift = cli.run(&["lock", "--check"]);
    assert_eq!(check_drift.status.code(), Some(1));
    assert!(
        CliRunner::stderr(&check_drift).contains("reference changed"),
        "{}",
        CliRunner::stderr(&check_drift)
    );

    let gen_drift = cli.run(&["gen", "--locked", "--dry-run", "rust", "."]);
    assert!(!gen_drift.status.success());
    assert!(
        CliRunner::stderr(&gen_drift).contains("reference changed"),
        "{}",
        CliRunner::stderr(&gen_drift)
    );

    // Corrupted lockfile returns exit code 1 from `xidlc lock --check`.
    fs::write(project.join(LOCK_FILE_NAME), "version = [\n").expect("corrupt lockfile");
    let check_corrupt = cli.run(&["lock", "--check"]);
    assert_eq!(check_corrupt.status.code(), Some(1));
    assert!(
        CliRunner::stderr(&check_corrupt).contains("cannot parse TOML"),
        "{}",
        CliRunner::stderr(&check_corrupt)
    );
}

#[test]
fn cli_gen_locked_and_lock_handle_local_only_and_missing_manifests() {
    let root = tempfile::tempdir().expect("temp root");
    let home = root.path().join("home");
    let empty_dir = root.path().join("empty");
    fs::create_dir_all(&empty_dir).expect("empty dir");

    let empty_cli = CliRunner::new(empty_dir, home.clone());
    let no_manifest = empty_cli.run(&["lock"]);
    assert!(!no_manifest.status.success());
    let no_manifest_err = CliRunner::stderr(&no_manifest);
    assert!(
        no_manifest_err.contains("no `xidl.toml` manifest found"),
        "{no_manifest_err}"
    );

    let dep = root.path().join("local-dep");
    let project = root.path().join("project");
    fs::create_dir_all(&dep).expect("dep dir");
    fs::create_dir_all(&project).expect("project dir");
    fs::write(dep.join("lib.idl"), "struct Stamp { int32 sec; };\n").expect("dep idl");
    fs::write(
        project.join("api.idl"),
        "#include \"local/lib.idl\"\nstruct Msg { Stamp stamp; };\n",
    )
    .expect("api idl");
    fs::write(
        project.join("xidl.toml"),
        "name = \"project\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n\n\
         [dependencies]\n\"local\" = { path = \"../local-dep\" }\n",
    )
    .expect("manifest");

    let cli = CliRunner::new(project.clone(), home);
    let out_dir = root.path().join("out");
    let out = cli.run(&[
        "gen",
        "--locked",
        "-o",
        out_dir.to_str().expect("utf8"),
        "rust",
        ".",
    ]);
    assert!(out.status.success(), "{}", CliRunner::stderr(&out));
    assert!(!project.join(LOCK_FILE_NAME).exists());
    let rendered = fs::read_to_string(out_dir.join("api.rs")).expect("read api.rs");
    assert!(rendered.contains("Msg"), "{rendered}");
    assert!(rendered.contains("Stamp"), "{rendered}");

    // Locking a local-only manifest writes a valid empty v1 lockfile that passes --check.
    let lock_local = cli.run(&["lock"]);
    assert!(
        lock_local.status.success(),
        "{}",
        CliRunner::stderr(&lock_local)
    );
    let lockfile = Lockfile::load(&project.join(LOCK_FILE_NAME)).expect("load local lockfile");
    assert_eq!(lockfile.version(), LOCK_SCHEMA_VERSION);
    assert!(lockfile.dependencies().is_empty());
    assert!(lockfile.plugins().is_empty());

    let check_local = cli.run(&["lock", "--check"]);
    assert!(
        check_local.status.success(),
        "{}",
        CliRunner::stderr(&check_local)
    );
}

#[test]
fn cli_gen_locked_enforces_lockfile_in_manifest_generate_mode() {
    let root = tempfile::tempdir().expect("temp root");
    let home = root.path().join("home");
    let repo = GitRepo::init(root.path().join("remote-dep"));
    let project = root.path().join("project");
    fs::create_dir_all(&project).expect("project dir");

    let commit_v1 = repo.commit_file(
        "lib.idl",
        "struct Stamp { int32 manifest_locked_v1; };\n",
        "v1",
    );
    repo.tag("v1.0.0");
    fs::write(
        project.join("api.idl"),
        "#include \"dep/lib.idl\"\nstruct Event { Stamp stamp; };\n",
    )
    .expect("api idl");
    let remote_src = repo.toml_src();
    fs::write(
        project.join("xidl.toml"),
        format!(
            "name = \"project\"\nversion = \"1.0.0\"\nfiles = [\"api.idl\"]\n\n\
             [dependencies]\n\"dep\" = {{ src = \"{remote_src}\", tag = \"v1.0.0\" }}\n\n\
             [[generate]]\ntarget = \"rust\"\nout_dir = \"gen/rust\"\n"
        ),
    )
    .expect("write manifest");

    let cli = CliRunner::new(project.clone(), home);
    let missing_lock = cli.run(&["gen", "--locked"]);
    assert!(!missing_lock.status.success());
    assert!(
        CliRunner::stderr(&missing_lock).contains("lockfile is missing in `--locked` mode"),
        "{}",
        CliRunner::stderr(&missing_lock)
    );
    assert!(!project.join("gen/rust/api.rs").exists());

    let locked = cli.run(&["lock"]);
    assert!(locked.status.success(), "{}", CliRunner::stderr(&locked));
    let lockfile = Lockfile::load(&project.join(LOCK_FILE_NAME)).expect("load lockfile");
    assert_eq!(lockfile.dependencies()[0].commit(), commit_v1);

    let gen_locked = cli.run(&["gen", "--locked"]);
    assert!(
        gen_locked.status.success(),
        "{}",
        CliRunner::stderr(&gen_locked)
    );
    let rendered = fs::read_to_string(project.join("gen/rust/api.rs")).expect("read api.rs");
    assert!(rendered.contains("manifest_locked_v1"), "{rendered}");
}
