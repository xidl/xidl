//! End-to-end CLI tests for declarative multi-target generation in `xidl.toml`.
#![cfg(all(
    feature = "cli",
    feature = "gen-rust",
    feature = "gen-rust-axum",
    feature = "gen-typescript",
    feature = "gen-typescript-rest",
    feature = "gen-openapi"
))]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const MODEL_IDL: &str = r#"
struct Item {
    string id;
    long count;
};
"#;

const STREAM_HTTP_IDL: &str = r#"
struct Item {
    string id;
    long count;
};

interface ItemsService {
    @client_stream
    @stream_codec("ndjson")
    @path("/items/upload")
    string upload_chunk(
        in string file_id,
        in sequence<octet> chunk
    );

    @get(path = "/items/{id}")
    Item get_item(@path string id);
};
"#;

const VERSIONED_IDL: &str = r#"
@version(in = "header", name = "X-Api-Version")
enum Versions {
    @rename("2025-01-01") v1,
    @rename("2025-04-01") v2,
};

struct Item {
    string id;
    @added(Versions::v2) string label;
};

interface Items {
    @get(path = "/items/{id}")
    Item get(@path string id);
};
"#;

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create fixture parent");
    }
    fs::write(path, content).expect("write fixture");
}

fn read_json(path: &Path) -> serde_json::Value {
    let text = fs::read_to_string(path).expect("read json output");
    serde_json::from_str(&text).expect("valid json output")
}

fn run_xidlc(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xidlc"))
        .current_dir(cwd)
        .env("RUST_LOG", "error")
        .args(args)
        .output()
        .expect("run xidlc")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn bare_gen_generates_multiple_targets_from_manifest() {
    let fixture = tempfile::tempdir().expect("create fixture dir");
    let project = fixture.path();

    write(&project.join("api.idl"), MODEL_IDL);
    write(
        &project.join("xidl.toml"),
        r#"
name = "items"
version = "1.0.0"

[[generate]]
target = "rust"
out_dir = "gen/rust"

[[generate]]
target = "typescript"
out_dir = "gen/ts"

[[generate]]
target = "openapi"
out_dir = "gen/openapi"
"#,
    );

    let output = run_xidlc(project, &["gen"]);
    assert!(output.status.success(), "{}", stderr(&output));

    let rust_source = fs::read_to_string(project.join("gen/rust/api.rs")).expect("read rust");
    let ts_source = fs::read_to_string(project.join("gen/ts/api.d.ts")).expect("read ts");
    let openapi_doc = read_json(&project.join("gen/openapi/openapi_api.json"));

    assert!(rust_source.contains("pub struct Item"), "{rust_source}");
    assert!(ts_source.contains("interface Item"), "{ts_source}");
    assert!(openapi_doc["components"]["schemas"]["Item"].is_object());
}

#[test]
fn manifest_mode_forwards_target_options_and_client_server_roles() {
    let fixture = tempfile::tempdir().expect("create fixture dir");
    let project = fixture.path();

    write(&project.join("api.idl"), STREAM_HTTP_IDL);
    write(
        &project.join("xidl.toml"),
        r#"
name = "items"
version = "1.0.0"

[[generate]]
target = "rust-axum"
out_dir = "gen/rust"
server = true
client = true
mock = true

[[generate]]
target = "ts-rest"
out_dir = "gen/ts"

[[generate]]
target = "openapi"
out_dir = "gen/openapi"
options = { openapi_version = "3.1" }
"#,
    );

    let output = run_xidlc(project, &["gen"]);
    assert!(output.status.success(), "{}", stderr(&output));

    let rust_source =
        fs::read_to_string(project.join("gen/rust/api.rs")).expect("read rust output");
    assert!(rust_source.contains("ItemsServiceClient"), "{rust_source}");
    assert!(rust_source.contains("ItemsServiceServer"), "{rust_source}");
    assert!(rust_source.contains("mockall::automock"), "{rust_source}");

    let ts_client =
        fs::read_to_string(project.join("gen/ts/api.client.ts")).expect("read ts client");
    assert!(ts_client.contains("ItemsServiceClient"), "{ts_client}");
    assert!(
        !project.join("gen/ts/api.server.ts").exists(),
        "default ts-rest target should emit client only"
    );

    let openapi_doc = read_json(&project.join("gen/openapi/openapi_api.json"));
    assert_eq!(openapi_doc["openapi"], "3.1.0");
}

#[test]
fn manifest_flag_out_dir_override_dry_run_and_target_filters() {
    let fixture = tempfile::tempdir().expect("create fixture dir");
    let root = fixture.path();
    let project = root.join("contracts");
    let caller_cwd = root.join("caller");
    let abs_out = root.join("abs-openapi");
    let override_out = root.join("override-out");
    fs::create_dir_all(&caller_cwd).expect("create caller cwd");

    write(&project.join("api.idl"), MODEL_IDL);
    write(
        &project.join("xidl.toml"),
        &format!(
            r#"
name = "items"
version = "1.0.0"

[[generate]]
target = "rust"
out_dir = "gen/rust"

[[generate]]
target = "ts"
out_dir = "gen/ts"

[[generate]]
target = "openapi"
out_dir = '{}'
"#,
            abs_out.display()
        ),
    );

    // Dry run from another directory writes nothing.
    let manifest_arg = project.join("xidl.toml");
    let dry = run_xidlc(
        &caller_cwd,
        &[
            "gen",
            "--dry-run",
            "--manifest",
            manifest_arg.to_str().expect("utf8 path"),
        ],
    );
    assert!(dry.status.success(), "{}", stderr(&dry));
    assert!(!project.join("gen").exists());
    assert!(!abs_out.exists());

    // Target filtering by canonical name matches alias (`ts` -> `typescript`) only.
    let filtered = run_xidlc(
        &caller_cwd,
        &[
            "gen",
            "-m",
            project.to_str().expect("utf8 path"),
            "--target",
            "typescript",
        ],
    );
    assert!(filtered.status.success(), "{}", stderr(&filtered));
    let ts_source = fs::read_to_string(project.join("gen/ts/api.d.ts")).expect("read ts output");
    assert!(ts_source.contains("interface Item"), "{ts_source}");
    assert!(!project.join("gen/rust").exists());
    assert!(!abs_out.exists());

    // `--out-dir` overrides relative `out_dir`s while preserving absolute `out_dir`.
    let overridden = run_xidlc(
        &caller_cwd,
        &[
            "gen",
            "-m",
            manifest_arg.to_str().expect("utf8 path"),
            "-o",
            override_out.to_str().expect("utf8 path"),
            "--target",
            "rust",
            "--target",
            "openapi",
        ],
    );
    assert!(overridden.status.success(), "{}", stderr(&overridden));
    let rust_source =
        fs::read_to_string(override_out.join("gen/rust/api.rs")).expect("read rust output");
    assert!(rust_source.contains("pub struct Item"), "{rust_source}");
    assert!(!override_out.join("gen/ts").exists());
    let openapi_doc = read_json(&abs_out.join("openapi_api.json"));
    assert!(openapi_doc["components"]["schemas"]["Item"].is_object());
}

#[test]
fn manifest_mode_respects_declared_and_overridden_api_versions() {
    let fixture = tempfile::tempdir().expect("create fixture dir");
    let project = fixture.path();

    write(&project.join("api.idl"), VERSIONED_IDL);
    write(
        &project.join("xidl.toml"),
        r#"
name = "items"
version = "1.0.0"

[[generate]]
target = "openapi"
out_dir = "gen/v1"
api_version = "v1"

[[generate]]
target = "openapi"
out_dir = "gen/all"
api_versions = "*"
"#,
    );

    let output = run_xidlc(project, &["gen"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let v1_doc = read_json(&project.join("gen/v1/openapi_api.v1.json"));
    assert!(v1_doc["components"]["schemas"]["v1.Item"]["properties"]["id"].is_object());
    assert!(v1_doc["components"]["schemas"]["v1.Item"]["properties"]["label"].is_null());
    assert!(!project.join("gen/v1/openapi_api.v2.json").exists());
    assert!(project.join("gen/all/openapi_api.v1.json").is_file());
    let v2_doc = read_json(&project.join("gen/all/openapi_api.v2.json"));
    assert!(v2_doc["components"]["schemas"]["v2.Item"]["properties"]["id"].is_object());
    assert!(v2_doc["components"]["schemas"]["v2.Item"]["properties"]["label"].is_object());

    let override_out = project.join("override");
    let overridden = run_xidlc(
        project,
        &[
            "gen",
            "-o",
            override_out.to_str().expect("utf8 path"),
            "--api-version",
            "v2",
        ],
    );
    assert!(overridden.status.success(), "{}", stderr(&overridden));
    for sub in ["gen/v1", "gen/all"] {
        assert!(!override_out.join(sub).join("openapi_api.v1.json").exists());
        let doc = read_json(&override_out.join(sub).join("openapi_api.v2.json"));
        assert!(doc["components"]["schemas"]["v2.Item"]["properties"]["label"].is_object());
    }
}

#[test]
fn manifest_mode_reports_clear_errors_and_preserves_single_target_cli() {
    let fixture = tempfile::tempdir().expect("create fixture dir");
    let empty_dir = fixture.path().join("empty");
    let no_targets = fixture.path().join("no-targets");
    let with_targets = fixture.path().join("with-targets");
    fs::create_dir_all(&empty_dir).expect("create empty dir");

    // 1. Missing manifest.
    let missing = run_xidlc(&empty_dir, &["gen"]);
    assert!(!missing.status.success());
    let missing_err = stderr(&missing);
    assert!(
        missing_err.contains("no `xidl.toml` manifest found"),
        "{missing_err}"
    );

    // 2. Empty [[generate]].
    write(
        &no_targets.join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n",
    );
    write(&no_targets.join("api.idl"), MODEL_IDL);
    let empty_gen = run_xidlc(&no_targets, &["gen"]);
    assert!(!empty_gen.status.success());
    let empty_gen_err = stderr(&empty_gen);
    assert!(
        empty_gen_err.contains("declares no `[[generate]]` targets"),
        "{empty_gen_err}"
    );
    assert!(empty_gen_err.contains("xidl.toml"), "{empty_gen_err}");

    // 3. Unknown --target filter.
    write(
        &with_targets.join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n\n[[generate]]\ntarget = \"rust\"\n\
         out_dir = \"gen/rust\"\n",
    );
    write(&with_targets.join("api.idl"), MODEL_IDL);
    let unknown = run_xidlc(&with_targets, &["gen", "--target", "openapi"]);
    assert!(!unknown.status.success());
    let unknown_err = stderr(&unknown);
    assert!(
        unknown_err.contains("target `openapi` matches no `[[generate]]`"),
        "{unknown_err}"
    );

    // 4. Combining --manifest or --target with <lang> fails.
    let combined = run_xidlc(
        &with_targets,
        &["gen", "--manifest", "xidl.toml", "rust", "api.idl"],
    );
    assert!(!combined.status.success());
    let combined_err = stderr(&combined);
    assert!(
        combined_err.contains("`--manifest` cannot be combined with a `<lang>` subcommand"),
        "{combined_err}"
    );

    // 5. Existing single-target CLI remains unchanged (plain IDL and manifest dir).
    let single = run_xidlc(
        &with_targets,
        &["gen", "-o", "single-out", "rust", "api.idl"],
    );
    assert!(single.status.success(), "{}", stderr(&single));
    let single_rust =
        fs::read_to_string(with_targets.join("single-out/api.rs")).expect("read single output");
    assert!(single_rust.contains("pub struct Item"), "{single_rust}");

    let single_dir = run_xidlc(&with_targets, &["gen", "-o", "single-dir-out", "rust", "."]);
    assert!(single_dir.status.success(), "{}", stderr(&single_dir));
    let dir_rust = fs::read_to_string(with_targets.join("single-dir-out/api.rs"))
        .expect("read manifest-dir single output");
    assert!(dir_rust.contains("pub struct Item"), "{dir_rust}");
}
