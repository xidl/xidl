use super::super::*;
use super::support::{
    COMMIT_A, COMMIT_B, FakeLockFetcher, FakeLockPluginSource, LockFixture, PAYLOAD,
};
use crate::library::LibraryError;
use crate::library::manifest::PluginRepo;
use crate::library::package::PackageStore;
use crate::library::plugin::{PluginBindings, PluginCache};
use crate::library::toolchain::target_triple;
use std::fs;
use std::sync::Arc;

#[test]
fn lock_records_remote_deps_and_plugins_and_ignores_path_entries() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    fs::create_dir_all(temp.path().join("local-dep")).expect("local dep");
    fs::write(temp.path().join("local-plugin"), "bin").expect("local plugin");

    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[dependencies]
"zeta" = { src = "github.com/xidl/zeta", rev = "bbbbbbb" }
"alpha" = { src = "github.com/xidl/alpha", tag = "v1.2.3" }
"local" = { path = "../local-dep" }

[plugins]
my-gen = { src = "https://github.com/acme/xidl-my-gen.git", tag = "v2.0.0" }
docs = "community/xidl-http-docs@0.3.0"
schema = "community/xidl-json-schema@^0.3.0"
dev = { path = "../local-plugin" }
"#,
    );

    let (fetcher, dep_state) =
        FakeLockFetcher::new(&[("alpha", "v1.2.3", COMMIT_A), ("zeta", "bbbbbbb", COMMIT_B)]);
    let (source, plugin_state) = FakeLockPluginSource::new(&["v0.3.0", "v0.3.2", "v0.4.0"]);
    let docs_sha = plugin_state.register_archive("v0.3.0", "xidl-http-docs", "docs");
    let schema_sha = plugin_state.register_archive("v0.3.2", "xidl-json-schema", "schema");
    let gen_sha = plugin_state.register_archive("v2.0.0", "xidl-my-gen", "gen");

    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    let lockfile = resolver.lock(&loaded).expect("generate lockfile");
    let triple = target_triple().expect("triple");

    assert_eq!(lockfile.version(), LOCK_SCHEMA_VERSION);
    let dep_names: Vec<&str> = lockfile.dependencies().iter().map(|d| d.name()).collect();
    assert_eq!(dep_names, ["alpha", "zeta"]);
    assert_eq!(
        lockfile.dependency("alpha").expect("alpha").commit(),
        COMMIT_A
    );
    assert_eq!(
        lockfile.dependency("zeta").expect("zeta").commit(),
        COMMIT_B
    );
    assert!(lockfile.dependency("local").is_none());

    let plugin_names: Vec<&str> = lockfile.plugins().iter().map(|p| p.name()).collect();
    assert_eq!(plugin_names, ["docs", "my-gen", "schema"]);
    assert_eq!(lockfile.plugin("docs").expect("docs").tag(), "v0.3.0");
    assert_eq!(
        lockfile.plugin("docs").expect("docs").checksum_for(triple),
        Some(docs_sha.as_str())
    );
    assert_eq!(lockfile.plugin("schema").expect("schema").tag(), "v0.3.2");
    assert_eq!(
        lockfile
            .plugin("schema")
            .expect("schema")
            .checksum_for(triple),
        Some(schema_sha.as_str())
    );
    assert_eq!(
        lockfile.plugin("my-gen").expect("my-gen").repo(),
        "github.com/acme/xidl-my-gen"
    );
    assert_eq!(
        lockfile
            .plugin("my-gen")
            .expect("my-gen")
            .checksum_for(triple),
        Some(gen_sha.as_str())
    );
    assert!(lockfile.plugin("dev").is_none());

    let reloaded = Lockfile::load(&loaded.lock_path()).expect("reload lockfile");
    assert_eq!(reloaded, lockfile);

    let first_text = fs::read_to_string(loaded.lock_path()).expect("read lockfile");
    resolver.check(&loaded).expect("check passes");

    dep_state.fetches.lock().expect("clear").clear();
    plugin_state.fetches.lock().expect("clear").clear();
    plugin_state.tag_calls.lock().expect("clear").clear();

    resolver.lock(&loaded).expect("idempotent second lock");
    let second_text = fs::read_to_string(loaded.lock_path()).expect("read second lockfile");
    assert_eq!(first_text, second_text);
    assert!(dep_state.fetches.lock().expect("fetches").is_empty());
    assert!(plugin_state.fetches.lock().expect("fetches").is_empty());
    assert!(plugin_state.tag_calls.lock().expect("tags").is_empty());
}

#[test]
fn locked_semver_plugin_stays_pinned_and_update_advances_it() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[plugins]
docs = "community/xidl-http-docs@^0.3.0"
notes = "community/xidl-notes@>=0.3.0"
"#,
    );

    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, plugin_state) = FakeLockPluginSource::new(&["v0.3.0"]);
    plugin_state.register_archive("v0.3.0", "xidl-http-docs", "docs-030");
    plugin_state.register_archive("v0.3.4", "xidl-http-docs", "docs-034");
    plugin_state.register_archive("v0.4.0", "xidl-http-docs", "docs-040");
    plugin_state.register_archive("v0.3.0", "xidl-notes", "notes-030");
    plugin_state.register_archive("v0.4.0", "xidl-notes", "notes-040");

    let plugin_root = temp.path().join("plugins");
    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(plugin_root.clone(), Box::new(source)),
    );

    let locked = resolver.lock(&loaded).expect("initial lock");
    assert_eq!(locked.plugin("docs").expect("docs").tag(), "v0.3.0");
    assert_eq!(locked.plugin("notes").expect("notes").tag(), "v0.3.0");

    {
        *plugin_state.tags.lock().expect("tags") =
            vec!["v0.3.0".into(), "v0.3.4".into(), "v0.4.0".into()];
    }
    plugin_state.tag_calls.lock().expect("clear").clear();
    plugin_state.fetches.lock().expect("clear").clear();

    let cache = PluginCache::with_root(
        plugin_root,
        Box::new(FakeLockPluginSource(Arc::clone(&plugin_state))),
    );
    let bindings = PluginBindings::from_manifests(std::slice::from_ref(&loaded));
    let docs_bin = bindings
        .resolve_locked(&cache, "docs", true)
        .expect("resolve locked docs")
        .expect("docs binary");
    let notes_bin = bindings
        .resolve_locked(&cache, "notes", true)
        .expect("resolve locked notes")
        .expect("notes binary");
    assert_eq!(fs::read_to_string(&docs_bin).expect("docs"), "docs-030");
    assert_eq!(fs::read_to_string(&notes_bin).expect("notes"), "notes-030");
    assert!(plugin_state.tag_calls.lock().expect("tag calls").is_empty());

    let before = plugin_state.fetches.lock().expect("fetches").len();
    let docs_again = bindings
        .resolve_locked(&cache, "docs", true)
        .expect("cached docs")
        .expect("docs binary");
    assert_eq!(docs_again, docs_bin);
    assert_eq!(plugin_state.fetches.lock().expect("fetches").len(), before);

    let kept = resolver.lock(&loaded).expect("re-lock preserves pins");
    assert_eq!(kept.plugin("docs").expect("docs").tag(), "v0.3.0");
    assert_eq!(kept.plugin("notes").expect("notes").tag(), "v0.3.0");

    let updated = resolver.update(&loaded).expect("update advances pins");
    assert_eq!(updated.plugin("docs").expect("docs").tag(), "v0.3.4");
    assert_eq!(updated.plugin("notes").expect("notes").tag(), "v0.4.0");
}

#[test]
fn lock_preserves_other_platform_checksums_and_update_replaces_them() {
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
    let foreign_triple = "other-arch-unknown-os";
    let foreign_sha = "1".repeat(64);
    let mut existing = LockedPlugin::new(
        "docs",
        PluginRepo::community().canonical(),
        "xidl-http-docs",
        "v0.3.0",
    );
    existing.insert_checksum(foreign_triple, &foreign_sha);
    Lockfile::new(Vec::new(), vec![existing])
        .write_atomic(&loaded.lock_path())
        .expect("seed foreign lockfile");

    let (fetcher, _) = FakeLockFetcher::new(&[]);
    let (source, plugin_state) = FakeLockPluginSource::new(&["v0.3.0", "v0.3.5"]);
    let host_sha = plugin_state.register_archive("v0.3.0", "xidl-http-docs", PAYLOAD);
    let updated_sha = plugin_state.register_archive("v0.3.5", "xidl-http-docs", "v035");

    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    let merged = resolver.lock(&loaded).expect("merge platform checksum");
    let docs = merged.plugin("docs").expect("docs");
    let triple = target_triple().expect("triple");
    assert_eq!(docs.tag(), "v0.3.0");
    assert_eq!(
        docs.checksum_for(foreign_triple),
        Some(foreign_sha.as_str())
    );
    assert_eq!(docs.checksum_for(triple), Some(host_sha.as_str()));

    let updated = resolver.update(&loaded).expect("update lockfile");
    let docs = updated.plugin("docs").expect("docs");
    assert_eq!(docs.tag(), "v0.3.5");
    assert_eq!(docs.checksum_for(foreign_triple), None);
    assert_eq!(docs.checksum_for(triple), Some(updated_sha.as_str()));
}

#[test]
fn update_refreshes_retagged_git_dependency_even_when_cached() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[dependencies]
"timestamp" = { src = "github.com/xidl/timestamp", tag = "v1.2.3" }
"#,
    );
    let (fetcher, dep_state) = FakeLockFetcher::new(&[("timestamp", "v1.2.3", COMMIT_A)]);
    let (source, _) = FakeLockPluginSource::new(&[]);
    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    let first = resolver.lock(&loaded).expect("first lock");
    assert_eq!(
        first.dependency("timestamp").expect("dep").commit(),
        COMMIT_A
    );

    {
        dep_state.commits.lock().expect("commits").insert(
            ("timestamp".to_string(), "v1.2.3".to_string()),
            COMMIT_B.to_string(),
        );
    }

    let kept = resolver
        .lock(&loaded)
        .expect("lock preserves existing commit");
    assert_eq!(
        kept.dependency("timestamp").expect("dep").commit(),
        COMMIT_A
    );

    let updated = resolver.update(&loaded).expect("update refreshes tag");
    assert_eq!(
        updated.dependency("timestamp").expect("dep").commit(),
        COMMIT_B
    );
}

#[test]
fn failed_lock_update_preserves_existing_lockfile_without_temp_files() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[dependencies]
"timestamp" = { src = "github.com/xidl/timestamp", tag = "v1.2.3" }
"#,
    );
    let (fetcher, dep_state) = FakeLockFetcher::new(&[("timestamp", "v1.2.3", COMMIT_A)]);
    let (source, _) = FakeLockPluginSource::new(&[]);
    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    resolver.lock(&loaded).expect("initial lock");
    let original = fs::read_to_string(loaded.lock_path()).expect("read original lockfile");

    {
        dep_state.commits.lock().expect("commits").insert(
            ("timestamp".to_string(), "v1.2.3".to_string()),
            "not-a-valid-commit".to_string(),
        );
    }
    match resolver.update(&loaded).expect_err("invalid commit fails") {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, loaded.lock_path());
            assert!(reason.contains("invalid commit"), "{reason}");
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    assert_eq!(
        fs::read_to_string(loaded.lock_path()).expect("existing lockfile preserved"),
        original
    );
    let temp_files = fs::read_dir(&proj)
        .expect("read project dir")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(temp_files, 0);
}
