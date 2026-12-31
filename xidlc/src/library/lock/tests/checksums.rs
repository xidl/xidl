use super::super::*;
use super::support::{FakeLockFetcher, FakeLockPluginSource, FakePluginState, LockFixture};
use crate::library::manifest::PluginRepo;
use crate::library::package::PackageStore;
use crate::library::plugin::PluginCache;
use crate::library::tests::plugin::support::digest as sha256_hex;
use crate::library::toolchain::{KNOWN_TARGET_TRIPLES, target_triple};
use std::collections::BTreeMap;
use std::fs;

#[test]
fn lock_records_all_published_target_checksums_and_ignores_unrelated_assets() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "demo"
version = "0.0.0"

[plugins]
typescript-rest-adapters = "community/xidl-typescript-rest-adapters@0.3.0"
"#,
    );

    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, plugin_state) = FakeLockPluginSource::new(&[]);
    let expected = plugin_state.register_all_target_checksums(
        "v0.3.0",
        "xidl-typescript-rest-adapters",
        "ts-adapters-v030",
    );
    plugin_state.register_asset_name("v0.3.0", "xidl-http-docs-x86_64-unknown-linux-musl.sha256");
    plugin_state.register_asset_name(
        "v0.3.0",
        "xidl-typescript-rest-adapters-riscv64gc-unknown-linux-gnu.sha256",
    );

    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    let lockfile = resolver.lock(&loaded).expect("lock all targets");
    let plugin = lockfile
        .plugin("typescript-rest-adapters")
        .expect("locked plugin");
    let community = PluginRepo::community().canonical();
    let host_triple = target_triple().expect("triple");
    assert_eq!(plugin.tag(), "v0.3.0");
    assert_eq!(plugin.checksums(), &expected);
    assert_eq!(
        *plugin_state.asset_list_calls.lock().expect("asset calls"),
        vec![(community.clone(), "v0.3.0".to_string())]
    );
    assert_eq!(plugin_state.fetches.lock().expect("fetches").len(), 1);
    let expected_text_calls: Vec<(String, String, String)> = KNOWN_TARGET_TRIPLES
        .iter()
        .copied()
        .filter(|triple| *triple != host_triple)
        .map(|triple| {
            (
                community.clone(),
                "v0.3.0".to_string(),
                format!("xidl-typescript-rest-adapters-{triple}.sha256"),
            )
        })
        .collect();
    assert_eq!(
        *plugin_state.asset_text_calls.lock().expect("text calls"),
        expected_text_calls
    );

    let first_text = fs::read_to_string(loaded.lock_path()).expect("read lockfile");
    plugin_state.fetches.lock().expect("clear").clear();
    plugin_state.tag_calls.lock().expect("clear").clear();
    plugin_state.asset_list_calls.lock().expect("clear").clear();
    plugin_state.asset_text_calls.lock().expect("clear").clear();

    resolver.lock(&loaded).expect("second lock is fully cached");
    assert_eq!(
        fs::read_to_string(loaded.lock_path()).expect("read second lockfile"),
        first_text
    );
    assert!(plugin_state.fetches.lock().expect("fetches").is_empty());
    assert!(plugin_state.tag_calls.lock().expect("tags").is_empty());
    assert!(
        plugin_state
            .asset_list_calls
            .lock()
            .expect("asset calls")
            .is_empty()
    );
    assert!(
        plugin_state
            .asset_text_calls
            .lock()
            .expect("text calls")
            .is_empty()
    );
}

#[test]
fn lock_supports_archive_suffix_sidecars_precedence_and_partial_releases() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[plugins]
my-gen = { src = "github.com/acme/xidl-my-gen", tag = "v1.0.0" }
"#,
    );

    let host_triple = target_triple().expect("triple");
    let foreign_unix = KNOWN_TARGET_TRIPLES
        .iter()
        .copied()
        .find(|triple| *triple != host_triple && !triple.contains("windows"))
        .expect("foreign unix triple");
    let foreign_win = KNOWN_TARGET_TRIPLES
        .iter()
        .copied()
        .find(|triple| *triple != host_triple && triple.contains("windows"))
        .expect("foreign windows triple");

    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, plugin_state) = FakeLockPluginSource::new(&[]);
    let host_sha = plugin_state.register_archive("v1.0.0", "xidl-my-gen", "v1");
    let unix_archive = FakePluginState::archive_name_for("xidl-my-gen", foreign_unix);
    let win_archive = FakePluginState::archive_name_for("xidl-my-gen", foreign_win);
    let unix_stem_sha = sha256_hex(b"my-gen-unix-stem");
    let unix_suffix_sha = sha256_hex(b"my-gen-unix-suffix");
    let win_sha = sha256_hex(b"my-gen-win-v1");
    let unix_stem_sidecar = format!("xidl-my-gen-{foreign_unix}.sha256");
    let win_sidecar = format!("{win_archive}.sha256");
    // Register both stem and archive-suffix sidecars for foreign_unix to verify precedence.
    plugin_state.register_sidecar_asset(
        "v1.0.0",
        &unix_stem_sidecar,
        &format!("{unix_stem_sha}  {unix_archive}\n"),
    );
    plugin_state.register_sidecar_asset(
        "v1.0.0",
        &format!("{unix_archive}.sha256"),
        &format!("{unix_suffix_sha}  {unix_archive}\n"),
    );
    plugin_state.register_sidecar_asset(
        "v1.0.0",
        &win_sidecar,
        &format!("{}  dist\\{win_archive}\r\n", win_sha.to_ascii_uppercase()),
    );

    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    let locked = resolver.lock(&loaded).expect("lock partial release");
    let expected = BTreeMap::from([
        (host_triple.to_string(), host_sha.clone()),
        (foreign_unix.to_string(), unix_stem_sha),
        (foreign_win.to_string(), win_sha.clone()),
    ]);
    assert_eq!(
        locked.plugin("my-gen").expect("my-gen").checksums(),
        &expected
    );
    assert_eq!(
        *plugin_state.asset_list_calls.lock().expect("asset calls"),
        vec![(
            "github.com/acme/xidl-my-gen".to_string(),
            "v1.0.0".to_string()
        )]
    );
    let text_calls = plugin_state
        .asset_text_calls
        .lock()
        .expect("text calls")
        .clone();
    assert_eq!(text_calls.len(), 2);
    assert!(text_calls.iter().any(|(repo, tag, asset)| {
        repo == "github.com/acme/xidl-my-gen" && tag == "v1.0.0" && asset == &unix_stem_sidecar
    }));
    assert!(text_calls.iter().any(|(repo, tag, asset)| {
        repo == "github.com/acme/xidl-my-gen" && tag == "v1.0.0" && asset == &win_sidecar
    }));

    let refreshed_unix_sha = sha256_hex(b"my-gen-unix-v1-rebuilt");
    plugin_state.register_sidecar_asset(
        "v1.0.0",
        &unix_stem_sidecar,
        &format!("{refreshed_unix_sha}  {unix_archive}\n"),
    );
    let updated = resolver.update(&loaded).expect("update partial release");
    let expected_updated = BTreeMap::from([
        (host_triple.to_string(), host_sha),
        (foreign_unix.to_string(), refreshed_unix_sha),
        (foreign_win.to_string(), win_sha),
    ]);
    assert_eq!(
        updated.plugin("my-gen").expect("my-gen").checksums(),
        &expected_updated
    );
}

#[test]
fn lock_backfills_missing_target_checksums_without_overwriting_existing_entries() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[plugins]
docs = "community/xidl-http-docs@^0.3.0"
"#,
    );

    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, plugin_state) = FakeLockPluginSource::new(&["v0.3.0", "v0.3.4"]);
    let mut expected =
        plugin_state.register_all_target_checksums("v0.3.0", "xidl-http-docs", "docs-v030");
    let host_triple = target_triple().expect("triple");
    let preserved_foreign = KNOWN_TARGET_TRIPLES
        .iter()
        .copied()
        .find(|triple| *triple != host_triple)
        .expect("foreign triple");
    let pinned_host_sha = "1".repeat(64);
    let pinned_foreign_sha = "2".repeat(64);
    let mut existing = LockedPlugin::new(
        "docs",
        PluginRepo::community().canonical(),
        "xidl-http-docs",
        "v0.3.0",
    );
    existing.insert_checksum(host_triple, &pinned_host_sha);
    existing.insert_checksum(preserved_foreign, &pinned_foreign_sha);
    expected.insert(host_triple.to_string(), pinned_host_sha);
    expected.insert(preserved_foreign.to_string(), pinned_foreign_sha);
    Lockfile::new(Vec::new(), vec![existing])
        .write_atomic(&loaded.lock_path())
        .expect("seed partial lockfile");

    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    let backfilled = resolver.lock(&loaded).expect("backfill missing triples");
    let docs = backfilled.plugin("docs").expect("docs");
    assert_eq!(docs.tag(), "v0.3.0");
    assert_eq!(docs.checksums(), &expected);
    assert!(plugin_state.tag_calls.lock().expect("tags").is_empty());
    assert!(plugin_state.fetches.lock().expect("fetches").is_empty());
    assert_eq!(
        *plugin_state.asset_list_calls.lock().expect("asset calls"),
        vec![(PluginRepo::community().canonical(), "v0.3.0".to_string())]
    );
    let text_calls = plugin_state
        .asset_text_calls
        .lock()
        .expect("text calls")
        .clone();
    assert_eq!(text_calls.len(), KNOWN_TARGET_TRIPLES.len() - 2);
    assert!(
        !text_calls
            .iter()
            .any(|(_, _, asset)| asset.contains(host_triple) || asset.contains(preserved_foreign)),
        "{text_calls:?}"
    );
}
