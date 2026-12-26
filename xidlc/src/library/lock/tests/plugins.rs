use super::super::*;
use super::support::{FakeLockPluginSource, LockFixture, PAYLOAD};
use crate::library::LibraryError;
use crate::library::manifest::{PluginPin, PluginRepo, PluginSpec};
use crate::library::plugin::{PluginBindings, PluginCache, PluginRequest};
use crate::library::toolchain::target_triple;
use semver::Version;
use std::fs;

#[test]
fn plugin_checksum_mismatch_is_rejected_for_fresh_and_cached_installs() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[plugins]
docs = "community/xidl-http-docs@0.3.0"
"#,
    );
    let (source, plugin_state) = FakeLockPluginSource::new(&[]);
    let real_sha = plugin_state.register_archive("v0.3.0", "xidl-http-docs", PAYLOAD);
    let wrong_sha = "0".repeat(64);
    assert_ne!(real_sha, wrong_sha);

    let triple = target_triple().expect("triple");
    let mut bad_plugin = LockedPlugin::new(
        "docs",
        PluginRepo::community().canonical(),
        "xidl-http-docs",
        "v0.3.0",
    );
    bad_plugin.insert_checksum(triple, &wrong_sha);
    Lockfile::new(Vec::new(), vec![bad_plugin.clone()])
        .write_atomic(&loaded.lock_path())
        .expect("write bad lockfile");

    let fresh_root = temp.path().join("fresh-plugins");
    let fresh_cache = PluginCache::with_root(fresh_root.clone(), Box::new(source));
    let bindings = PluginBindings::from_manifests(std::slice::from_ref(&loaded));
    match bindings
        .resolve_locked(&fresh_cache, "docs", true)
        .expect_err("fresh checksum mismatch must fail")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(reason.contains("lockfile checksum mismatch"), "{reason}");
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }
    let tag_dir = fresh_root
        .join("github.com")
        .join("xidl")
        .join("xidl-community")
        .join("v0.3.0");
    if tag_dir.exists() {
        assert_eq!(fs::read_dir(&tag_dir).expect("read tag dir").count(), 0);
    }

    let mut good_plugin = bad_plugin.clone();
    good_plugin.insert_checksum(triple, &real_sha);
    Lockfile::new(Vec::new(), vec![good_plugin])
        .write_atomic(&loaded.lock_path())
        .expect("write good lockfile");
    bindings
        .resolve_locked(&fresh_cache, "docs", true)
        .expect("initial verified install");

    Lockfile::new(Vec::new(), vec![bad_plugin.clone()])
        .write_atomic(&loaded.lock_path())
        .expect("write tampered lockfile");
    match bindings
        .resolve_locked(&fresh_cache, "docs", true)
        .expect_err("tampered checksum after install must fail")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(reason.contains("lockfile checksum mismatch"), "{reason}");
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }

    let fetches_before = plugin_state.fetches.lock().expect("fetches").len();
    let path_spec = PluginSpec::Path {
        path: "local".to_string(),
    };
    match fresh_cache
        .ensure_locked(&PluginRequest::new("docs", &proj, &path_spec), &bad_plugin)
        .expect_err("path spec cannot use ensure_locked")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(reason.contains("local path plugin"), "{reason}");
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }

    let exact_spec = PluginSpec::Community {
        bin: "xidl-http-docs".to_string(),
        pin: PluginPin::Exact(Version::new(0, 4, 0)),
    };
    match fresh_cache
        .ensure_locked(&PluginRequest::new("docs", &proj, &exact_spec), &bad_plugin)
        .expect_err("mismatched exact version must fail")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(
                reason.contains("does not match pinned version") && reason.contains("v0.4.0"),
                "{reason}"
            );
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }
    assert_eq!(
        plugin_state.fetches.lock().expect("fetches").len(),
        fetches_before
    );
}

#[test]
fn plugin_bindings_requires_platform_checksum_when_locked_and_reconciles_multi_locks() {
    let temp = tempfile::tempdir().expect("temp dir");
    let manifest_toml = r#"
name = "svc"
version = "1.0.0"

[plugins]
docs = "community/xidl-http-docs@^0.3.0"
"#;
    let left = LockFixture::write_manifest(&temp.path().join("left"), manifest_toml);
    let (source, plugin_state) = FakeLockPluginSource::new(&["v0.3.0", "v0.3.4"]);
    let sha_030 = plugin_state.register_archive("v0.3.0", "xidl-http-docs", "v030");
    let cache = PluginCache::with_root(temp.path().join("plugins"), Box::new(source));

    let bindings = PluginBindings::from_manifests(std::slice::from_ref(&left));
    match bindings
        .resolve_locked(&cache, "docs", true)
        .expect_err("missing lockfile")
    {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, left.lock_path());
            assert!(
                reason.contains("missing") && reason.contains("--locked"),
                "{reason}"
            );
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    let mut foreign_only = LockedPlugin::new(
        "docs",
        PluginRepo::community().canonical(),
        "xidl-http-docs",
        "v0.3.0",
    );
    foreign_only.insert_checksum("other-arch-unknown-os", "2".repeat(64));
    Lockfile::new(Vec::new(), vec![foreign_only])
        .write_atomic(&left.lock_path())
        .expect("write foreign-only lockfile");

    match bindings
        .resolve_locked(&cache, "docs", true)
        .expect_err("missing host triple checksum under locked=true")
    {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, left.lock_path());
            assert!(reason.contains("no locked checksum"), "{reason}");
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    let unlocked_bin = bindings
        .resolve_locked(&cache, "docs", false)
        .expect("unlocked install uses pinned tag")
        .expect("docs bin");
    assert_eq!(fs::read_to_string(unlocked_bin).expect("bin"), "v030");
    assert!(plugin_state.tag_calls.lock().expect("tags").is_empty());

    let right = LockFixture::write_manifest(&temp.path().join("right"), manifest_toml);
    let triple = target_triple().expect("triple");
    let mut matching_right = LockedPlugin::new(
        "docs",
        PluginRepo::community().canonical(),
        "xidl-http-docs",
        "v0.3.0",
    );
    matching_right.insert_checksum(triple, &sha_030);
    Lockfile::new(Vec::new(), vec![matching_right.clone()])
        .write_atomic(&right.lock_path())
        .expect("write agreeing right lockfile");
    let combined = PluginBindings::from_manifests(&[left.clone(), right.clone()]);
    combined
        .resolve_locked(&cache, "docs", false)
        .expect("agreeing lockfiles resolve");

    let mut left_conflict = matching_right.clone();
    left_conflict.insert_checksum(triple, "9".repeat(64));
    Lockfile::new(Vec::new(), vec![left_conflict])
        .write_atomic(&left.lock_path())
        .expect("write conflicting checksum lockfile");
    match combined
        .resolve_locked(&cache, "docs", true)
        .expect_err("conflicting checksums must fail")
    {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, right.lock_path());
            assert!(reason.contains("disagree"), "{reason}");
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    Lockfile::new(
        Vec::new(),
        vec![LockedPlugin::new(
            "docs",
            PluginRepo::community().canonical(),
            "xidl-http-docs",
            "v0.3.4",
        )],
    )
    .write_atomic(&right.lock_path())
    .expect("write conflicting tag lockfile");
    match combined
        .resolve_locked(&cache, "docs", false)
        .expect_err("disagreeing tags must fail")
    {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, right.lock_path());
            assert!(reason.contains("disagree"), "{reason}");
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    let local_dir = temp.path().join("local-plugin-proj");
    fs::create_dir_all(&local_dir).expect("local dir");
    let tool = local_dir.join("dev-tool");
    fs::write(&tool, "bin").expect("tool");
    let local_manifest = LockFixture::write_manifest(
        &local_dir,
        r#"
name = "local"
version = "1.0.0"

[plugins]
dev = { path = "dev-tool" }
"#,
    );
    let resolved_local = PluginBindings::from_manifests(&[local_manifest])
        .resolve_locked(&cache, "dev", true)
        .expect("path plugin ignores lockfile")
        .expect("resolved path");
    assert_eq!(resolved_local, tool.canonicalize().expect("canonical tool"));
}
