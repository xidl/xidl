//! Plugin cache tests. The fake source never touches the network.

mod edge_cases;
mod github_http;
pub(in crate::library) mod support;

use super::support::write;
use crate::library::plugin::{PluginBindings, PluginRequest};
use crate::library::{PluginRepo, PluginSpec};
use std::fs;
use support::{
    Harness, PAYLOAD, RecordedDownload, archive_name, cached, digest, exact, load_manifest,
    only_plugin, pack, plugin_err, requirement,
};

#[cfg(unix)]
use support::assert_executable;

#[test]
fn exact_version_downloads_without_listing_releases() {
    let bin = "xidl-http-docs";
    let bytes = pack(bin);
    let digest = digest(&bytes);
    let sidecar = format!("{digest}  {}\n", archive_name(bin));
    let harness = Harness::new("exact", &["v9.9.9"], bytes, &sidecar);
    let spec = exact(bin, "0.3.0");

    let path = harness.ensure("docs", &spec).expect("install exact plugin");

    assert_eq!(fs::read_to_string(&path).expect("read plugin"), PAYLOAD);
    assert_eq!(
        path,
        cached(&harness.root, &PluginRepo::community(), "v0.3.0", bin)
    );
    #[cfg(unix)]
    assert_executable(&path);
    assert!(harness.tag_repos().is_empty());
    assert_eq!(
        harness.fetches(),
        vec![RecordedDownload {
            repo: PluginRepo::community(),
            tag: "v0.3.0".to_string(),
            archive: archive_name(bin),
            plugin: "docs".to_string(),
        }]
    );

    let again = harness.ensure("docs", &spec).expect("reuse cached plugin");
    assert_eq!(again, path);
    assert_eq!(harness.fetches().len(), 1);
}

#[test]
fn bare_sha256_sidecar_is_accepted() {
    let bin = "xidl-http-docs";
    let bytes = pack(bin);
    let harness = Harness::new("bare-sha", &[], bytes.clone(), &digest(&bytes));
    let path = harness
        .ensure("docs", &exact(bin, "0.3.0"))
        .expect("install from a bare digest");
    assert_eq!(fs::read_to_string(path).expect("read plugin"), PAYLOAD);
}

#[test]
fn requirement_selects_the_highest_matching_release() {
    let bin = "xidl-http-docs";
    let bytes = pack(bin);
    let harness = Harness::new(
        "range",
        &["v0.2.0", "v0.3.0", "v0.3.4", "v1.0.0", "nope"],
        bytes.clone(),
        &digest(&bytes),
    );

    let path = harness
        .ensure("docs", &requirement(bin, "^0.3.0"))
        .expect("install ranged plugin");

    assert_eq!(
        path,
        cached(&harness.root, &PluginRepo::community(), "v0.3.4", bin)
    );
    assert_eq!(harness.tag_repos(), vec![PluginRepo::community()]);
    assert_eq!(
        harness.fetches(),
        vec![RecordedDownload {
            repo: PluginRepo::community(),
            tag: "v0.3.4".to_string(),
            archive: archive_name(bin),
            plugin: "docs".to_string(),
        }]
    );
}

#[test]
fn requirement_reuses_the_newest_cached_match() {
    let bin = "xidl-http-docs";
    let repo = PluginRepo::community();
    let harness = Harness::new("cached-range", &["v9.9.9"], Vec::new(), "");
    write(&cached(&harness.root, &repo, "v0.3.0", bin), "old");
    write(&cached(&harness.root, &repo, "v0.3.2", bin), "new");
    write(&cached(&harness.root, &repo, "v0.4.0", bin), "too-new");

    let path = harness
        .ensure("docs", &requirement(bin, "^0.3.0"))
        .expect("reuse cached range");

    assert_eq!(fs::read_to_string(path).expect("read cached plugin"), "new");
    assert!(harness.tag_repos().is_empty());
    assert!(harness.fetches().is_empty());
}

#[test]
fn checksum_mismatch_rejects_the_archive_and_leaves_no_binary() {
    let bin = "xidl-http-docs";
    let bytes = pack(bin);
    let wrong = "0".repeat(64);
    assert_ne!(wrong, digest(&bytes));
    let harness = Harness::new("mismatch", &[], bytes, &wrong);

    let error = harness
        .ensure("api-guide", &exact(bin, "0.3.0"))
        .expect_err("checksum must fail");
    let (name, reason) = plugin_err(error);
    assert_eq!(name, "api-guide");
    assert!(reason.contains("checksum mismatch"), "{reason}");

    let installed = cached(&harness.root, &PluginRepo::community(), "v0.3.0", bin);
    assert!(!installed.exists(), "{}", installed.display());
    let tag_dir = installed.parent().expect("tag directory");
    if tag_dir.exists() {
        assert_eq!(fs::read_dir(tag_dir).expect("read tag dir").count(), 0);
    }
}

#[test]
fn invalid_checksum_file_names_the_plugin() {
    let bin = "xidl-http-docs";
    let harness = Harness::new("bad-sha", &[], pack(bin), "not-a-digest");
    let error = harness
        .ensure("api-guide", &exact(bin, "0.3.0"))
        .expect_err("bad sidecar");
    let (name, reason) = plugin_err(error);
    assert_eq!(name, "api-guide");
    assert!(reason.contains("is not a SHA-256 digest"), "{reason}");
}

#[test]
fn archive_without_the_binary_fails() {
    let bytes = pack("other-file");
    let harness = Harness::new("missing-bin", &[], bytes.clone(), &digest(&bytes));
    let error = harness
        .ensure("api-guide", &exact("xidl-http-docs", "0.3.0"))
        .expect_err("missing binary");
    let (name, reason) = plugin_err(error);
    assert_eq!(name, "api-guide");
    assert!(reason.contains("xidl-http-docs"), "{reason}");
    assert!(reason.contains("does not contain binary"), "{reason}");
}

#[test]
fn third_party_release_uses_the_declared_tag_and_binary() {
    let spec = only_plugin(
        r#"my-gen = { src = "https://github.com/acme/xidl-my-gen.git", tag = "v1.2.3" }"#,
    );
    let bin = spec.bin().expect("default binary");
    let bytes = pack(bin);
    let harness = Harness::new("github", &["v9.9.9"], bytes.clone(), &digest(&bytes));

    let path = harness
        .ensure("my-gen", &spec)
        .expect("install github plugin");

    let repo = spec.repo().expect("github repo");
    assert_eq!(path, cached(&harness.root, repo, "v1.2.3", bin));
    assert_eq!(bin, "xidl-my-gen");
    assert!(harness.tag_repos().is_empty());
    assert_eq!(
        harness.fetches(),
        vec![RecordedDownload {
            repo: repo.clone(),
            tag: "v1.2.3".to_string(),
            archive: archive_name(bin),
            plugin: "my-gen".to_string(),
        }]
    );
}

#[test]
fn local_path_resolves_relative_to_the_manifest_directory() {
    let harness = Harness::new("local", &[], Vec::new(), "");
    let manifest_dir = harness.root.join("lib");
    fs::create_dir_all(&manifest_dir).expect("manifest directory");
    let binary = harness.root.join("bin").join("tool");
    write(&binary, "local");
    let spec = PluginSpec::Path {
        path: "../bin/tool".to_string(),
    };

    let resolved = harness
        .cache
        .ensure(&PluginRequest::new("docs", &manifest_dir, &spec))
        .expect("local plugin");

    assert_eq!(resolved, fs::canonicalize(&binary).expect("canonical tool"));
    assert!(resolved.is_file());
    assert!(harness.fetches().is_empty());
}

#[test]
fn missing_local_binary_names_the_resolved_path() {
    let harness = Harness::new("missing-local", &[], Vec::new(), "");
    let spec = PluginSpec::Path {
        path: "missing-tool".to_string(),
    };
    let error = harness
        .ensure("docs", &spec)
        .expect_err("missing local plugin");
    let (name, reason) = plugin_err(error);
    let expected = harness.root.join("missing-tool").display().to_string();
    assert_eq!(name, "docs");
    assert!(reason.contains("does not exist"), "{reason}");
    assert!(reason.contains(&expected), "{reason}");
}

#[test]
fn conflicting_manifests_fail_before_download() {
    let bin = "xidl-http-docs";
    let bytes = pack(bin);
    let harness = Harness::new(
        "conflict",
        &["v0.3.0", "v0.4.0"],
        bytes.clone(),
        &digest(&bytes),
    );
    let left = load_manifest(
        &harness.root.join("left"),
        "docs = \"community/xidl-http-docs@^0.3.0\"",
    );
    let right = load_manifest(
        &harness.root.join("right"),
        "docs = \"community/xidl-http-docs@^0.4.0\"",
    );
    let bindings = PluginBindings::from_manifests(&[left.clone(), right.clone()]);

    let error = bindings
        .resolve(&harness.cache, "docs")
        .expect_err("conflict");
    let (name, reason) = plugin_err(error);

    assert_eq!(name, "docs");
    assert!(reason.contains("plugins.docs"), "{reason}");
    assert!(
        reason.contains(&left.path().display().to_string()),
        "{reason}"
    );
    assert!(
        reason.contains(&right.path().display().to_string()),
        "{reason}"
    );
    assert!(harness.tag_repos().is_empty());
    assert!(harness.fetches().is_empty());
}
