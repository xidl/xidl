//! Driver tests for declarative `[[generate]]` manifest execution.

use super::super::{Driver, ManifestGenerate};
use crate::error::IdlcError;
use crate::library::{LibraryError, LibraryLoader, LoadedManifest};
use std::fs;
use std::path::Path;

const VERSIONED_API: &str = r#"
@version(in = "header", name = "X-Demo-Version")
enum Versions {
    v1,
    v2,
};

struct Item {
    string name;
    @added(Versions::v2) string label;
};
"#;

#[cfg(feature = "gen-openapi")]
const VERSIONED_HTTP_API: &str = r#"
@version(in = "header", name = "X-Demo-Version")
enum Versions {
    v1,
    v2,
};

struct Item {
    string name;
    @added(Versions::v2) string label;
};

interface Items {
    @client_stream
    @stream_codec("ndjson")
    @path("/items/upload")
    string upload(in sequence<octet> chunk);

    @get(path = "/items")
    Item get();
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
    serde_json::from_str(&text).expect("parse json output")
}

#[test]
fn run_manifest_reports_missing_manifest() {
    let dir = tempfile::tempdir().expect("tempdir");
    let err = Driver::run_manifest(ManifestGenerate::new(dir.path()))
        .expect_err("missing manifest must fail");
    assert!(
        matches!(
            &err,
            IdlcError::Library(LibraryError::ManifestNotFound { path }) if path == dir.path()
        ),
        "{err:?}"
    );
}

#[test]
fn run_manifest_rejects_empty_generate_section() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        &dir.path().join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n",
    );
    write(&dir.path().join("api.idl"), VERSIONED_API);

    let err = Driver::run_manifest(ManifestGenerate::new(dir.path()))
        .expect_err("empty generate targets must fail");
    assert!(
        matches!(
            &err,
            IdlcError::Contract(msg)
                if msg.contains("xidl.toml") && msg.contains("declares no `[[generate]]` targets")
        ),
        "{err:?}"
    );
}

#[test]
fn run_manifest_rejects_unmatched_partial_and_blank_target_filters() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        &dir.path().join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n\n[[generate]]\ntarget = \"version-map\"\n\
         out_dir = \"gen/map\"\n",
    );
    write(&dir.path().join("api.idl"), VERSIONED_API);

    for (filters, missing) in [
        (vec!["unknown".into()], "unknown"),
        (vec!["   ".into()], "   "),
        (vec!["version-map".into(), "missing".into()], "missing"),
    ] {
        let err = Driver::run_manifest(ManifestGenerate::new(dir.path()).with_targets(filters))
            .expect_err("unmatched filter must fail");
        assert!(
            matches!(
                &err,
                IdlcError::Contract(msg)
                    if msg.contains("xidl.toml")
                        && msg.contains(&format!("target `{missing}` matches no `[[generate]]`"))
            ),
            "{err:?}"
        );
    }
    assert!(
        !dir.path().join("gen/map").exists(),
        "failed filter validation must abort before writing outputs"
    );
}

#[test]
fn run_manifest_rejects_invalid_version_overrides() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        &dir.path().join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n\n[[generate]]\ntarget = \"version-map\"\n\
         out_dir = \"gen/map\"\n",
    );
    write(&dir.path().join("api.idl"), VERSIONED_API);

    let conflict = Driver::run_manifest(
        ManifestGenerate::new(dir.path())
            .with_api_version(Some("v1".into()))
            .with_api_versions(Some("*".into())),
    )
    .expect_err("conflicting overrides must fail");
    assert!(
        matches!(
            &conflict,
            IdlcError::Contract(msg) if msg.contains("both `api_version` and `api_versions`")
        ),
        "{conflict:?}"
    );

    let blank_single =
        Driver::run_manifest(ManifestGenerate::new(dir.path()).with_api_version(Some("  ".into())))
            .expect_err("blank api_version override must fail");
    assert!(
        matches!(
            &blank_single,
            IdlcError::Contract(msg)
                if msg.contains("`api_version` override must not be empty")
        ),
        "{blank_single:?}"
    );

    let blank_multi = Driver::run_manifest(
        ManifestGenerate::new(dir.path()).with_api_versions(Some(String::new())),
    )
    .expect_err("blank api_versions override must fail");
    assert!(
        matches!(
            &blank_multi,
            IdlcError::Contract(msg)
                if msg.contains("`api_versions` override must not be empty")
        ),
        "{blank_multi:?}"
    );
}

#[test]
fn run_manifest_handles_paths_dry_run_and_alias_filter_exclusion() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = dir.path().join("project");
    let abs_out = dir.path().join("abs-out");
    let override_out = dir.path().join("override-out");

    write(
        &project.join("xidl.toml"),
        &format!(
            "name = \"demo\"\nversion = \"1.0.0\"\n\n\
             [[generate]]\ntarget = \"version_map\"\nout_dir = \"gen/rel\"\n\n\
             [[generate]]\ntarget = \"version-map\"\nout_dir = '{}'\n",
            abs_out.display()
        ),
    );
    write(&project.join("api.idl"), VERSIONED_API);

    // Dry run creates no directories.
    Driver::run_manifest(ManifestGenerate::new(&project).with_dry_run(true))
        .expect("dry run succeeds");
    assert!(!project.join("gen/rel").exists());
    assert!(!abs_out.exists());

    // Relative out_dir joins CLI override base while absolute out_dir stays absolute.
    let loaded = LoadedManifest::require(&project).expect("load manifest");
    let resolved = LibraryLoader::new()
        .resolve(&[loaded.path().to_path_buf()])
        .expect("resolve inputs");
    Driver::run_manifest_resolved(
        ManifestGenerate::new(&project).with_out_dir(Some(override_out.clone())),
        loaded,
        resolved,
    )
    .expect("run manifest resolved");

    let rel_doc = read_json(&override_out.join("gen/rel/api.version-map.json"));
    let abs_doc = read_json(&abs_out.join("api.version-map.json"));
    assert_eq!(rel_doc["format"], 2);
    assert_eq!(rel_doc["versions"][0]["id"], "v1");
    assert_eq!(rel_doc["versions"][1]["id"], "v2");
    assert_eq!(abs_doc, rel_doc);
    assert!(!project.join("gen/rel").exists());

    // Adding an unavailable target proves filtering skips non-matching entries cleanly.
    write(
        &project.join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n\n\
         [[generate]]\ntarget = \"version_map\"\nout_dir = \"gen/rel\"\n\n\
         [[generate]]\ntarget = \"never-run-missing-plugin\"\nout_dir = \"gen/skipped\"\n",
    );
    let loaded_filtered = LoadedManifest::require(&project).expect("load filtered manifest");
    Driver::run_manifest_loaded(
        ManifestGenerate::new(&project)
            .with_targets(vec![" version-map ".into(), "version_map".into()]),
        loaded_filtered,
    )
    .expect("canonical and duplicate alias filter succeeds");

    let manifest_rel_doc = read_json(&project.join("gen/rel/api.version-map.json"));
    assert_eq!(manifest_rel_doc, rel_doc);
    assert!(!project.join("gen/skipped").exists());
}

#[test]
fn run_manifest_checks_compiler_version_range() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        &dir.path().join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ncompiler = \">=99.0.0\"\n\n\
         [[generate]]\ntarget = \"version-map\"\nout_dir = \"gen/map\"\n",
    );
    write(&dir.path().join("api.idl"), VERSIONED_API);

    let err = Driver::run_manifest(ManifestGenerate::new(dir.path()).with_dry_run(true))
        .expect_err("unreachable compiler range must fail");
    assert!(
        matches!(
            &err,
            IdlcError::Library(LibraryError::Toolchain { requirement, .. })
                if requirement == ">=99.0.0"
        ),
        "{err:?}"
    );
}

#[cfg(feature = "gen-openapi")]
#[test]
fn run_manifest_forwards_target_options_and_version_overrides() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = dir.path().join("project");
    write(
        &project.join("xidl.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\n\n\
         [[generate]]\ntarget = \"openapi\"\nout_dir = \"gen/openapi\"\n\
         api_version = \"v1\"\noptions = { openapi_version = \"3.1\" }\n",
    );
    write(&project.join("api.idl"), VERSIONED_HTTP_API);

    // Override `api_version = "v1"` with `api_versions = "*"` while keeping `options`.
    Driver::run_manifest(ManifestGenerate::new(&project).with_api_versions(Some("*".into())))
        .expect("api_versions override succeeds");
    let v1 = read_json(&project.join("gen/openapi/openapi_api.v1.json"));
    let v2 = read_json(&project.join("gen/openapi/openapi_api.v2.json"));
    assert_eq!(v1["openapi"], "3.1.0");
    assert_eq!(v2["openapi"], "3.1.0");
    assert!(v1["components"]["schemas"]["v1.Item"]["properties"]["name"].is_object());
    assert!(v1["components"]["schemas"]["v1.Item"]["properties"]["label"].is_null());
    assert!(v2["components"]["schemas"]["v2.Item"]["properties"]["name"].is_object());
    assert!(v2["components"]["schemas"]["v2.Item"]["properties"]["label"].is_object());

    // Override with trimmed single `api_version = " v2 "`.
    let single_out = dir.path().join("single-v2");
    Driver::run_manifest(
        ManifestGenerate::new(&project)
            .with_out_dir(Some(single_out.clone()))
            .with_api_version(Some(" v2 ".into())),
    )
    .expect("single api_version override succeeds");
    assert!(!single_out.join("gen/openapi/openapi_api.v1.json").exists());
    let single_v2 = read_json(&single_out.join("gen/openapi/openapi_api.v2.json"));
    assert_eq!(single_v2["openapi"], "3.1.0");
    assert!(single_v2["components"]["schemas"]["v2.Item"]["properties"]["label"].is_object());
}
