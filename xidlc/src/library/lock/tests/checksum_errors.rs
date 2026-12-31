use super::super::*;
use super::support::{
    FakeLockFetcher, FakeLockPluginSource, FakePluginState, LockFixture, PAYLOAD,
};
use crate::library::LibraryError;
use crate::library::package::PackageStore;
use crate::library::plugin::PluginCache;
use crate::library::tests::plugin::support::digest as sha256_hex;
use crate::library::toolchain::{KNOWN_TARGET_TRIPLES, target_triple};
use std::fs;

#[test]
fn lock_fails_when_host_archive_is_missing_or_sidecar_download_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let plugins_root = temp.path().join("plugins");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[plugins]
docs = "community/xidl-http-docs@0.3.0"
"#,
    );

    let host_triple = target_triple().expect("triple");
    let foreign_triple = KNOWN_TARGET_TRIPLES
        .iter()
        .copied()
        .find(|triple| *triple != host_triple)
        .expect("foreign triple");
    let foreign_archive = FakePluginState::archive_name_for("xidl-http-docs", foreign_triple);

    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, plugin_state) = FakeLockPluginSource::new(&[]);
    plugin_state.register_sidecar_asset(
        "v0.3.0",
        &format!("xidl-http-docs-{foreign_triple}.sha256"),
        &format!("{}  {foreign_archive}\n", sha256_hex(b"foreign")),
    );
    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(plugins_root.clone(), Box::new(source)),
    );

    match resolver
        .lock(&loaded)
        .expect_err("missing host archive must fail")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(reason.contains("missing fake archive"), "{reason}");
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }
    assert!(!loaded.lock_path().exists());

    // Listed sidecar asset whose download fails must fail closed and leave no staging dir.
    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, fail_state) = FakeLockPluginSource::new(&[]);
    fail_state.register_archive("v0.3.0", "xidl-http-docs", PAYLOAD);
    fail_state.register_asset_name("v0.3.0", &format!("xidl-http-docs-{foreign_triple}.sha256"));
    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg-2"), Box::new(fetcher)),
        PluginCache::with_root(plugins_root.clone(), Box::new(source)),
    );

    match resolver
        .lock(&loaded)
        .expect_err("failed sidecar fetch must fail closed")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(reason.contains("missing fake asset text"), "{reason}");
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }
    assert!(!loaded.lock_path().exists());
    assert_eq!(
        fs::read_dir(&plugins_root)
            .expect("read plugins dir")
            .count(),
        0
    );
}

#[test]
fn lock_update_preserves_existing_lockfile_on_bad_sidecar_or_asset_list_error() {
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

    let host_triple = target_triple().expect("triple");
    let foreign_triple = KNOWN_TARGET_TRIPLES
        .iter()
        .copied()
        .find(|triple| *triple != host_triple)
        .expect("foreign triple");
    let foreign_sidecar = format!("xidl-http-docs-{foreign_triple}.sha256");
    let foreign_archive = FakePluginState::archive_name_for("xidl-http-docs", foreign_triple);
    let good_sidecar = format!("{}  {foreign_archive}\n", sha256_hex(b"foreign"));

    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, plugin_state) = FakeLockPluginSource::new(&[]);
    plugin_state.register_archive("v0.3.0", "xidl-http-docs", PAYLOAD);
    plugin_state.register_sidecar_asset("v0.3.0", &foreign_sidecar, &good_sidecar);

    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );
    resolver.lock(&loaded).expect("seed valid lockfile");
    let original = fs::read_to_string(loaded.lock_path()).expect("read original lockfile");

    plugin_state.register_sidecar_asset("v0.3.0", &foreign_sidecar, "not-a-valid-sha256\n");
    match resolver
        .update(&loaded)
        .expect_err("malformed foreign sidecar must fail")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(
                reason.contains("is not a SHA-256 digest") && reason.contains(&foreign_archive),
                "{reason}"
            );
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(loaded.lock_path()).expect("preserve existing lockfile"),
        original
    );

    // Restore a valid sidecar before testing asset-list failure in isolation.
    plugin_state.register_sidecar_asset("v0.3.0", &foreign_sidecar, &good_sidecar);
    {
        *plugin_state
            .asset_list_error
            .lock()
            .expect("asset list error") = Some("simulated GitHub API rate limit".to_string());
    }
    match resolver
        .update(&loaded)
        .expect_err("asset list failure must fail closed")
    {
        LibraryError::Plugin { name, reason } => {
            assert_eq!(name, "docs");
            assert!(
                reason.contains("simulated GitHub API rate limit"),
                "{reason}"
            );
        }
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(loaded.lock_path()).expect("preserve existing lockfile"),
        original
    );
    let temp_files = fs::read_dir(&proj)
        .expect("read project dir")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(temp_files, 0);
}
