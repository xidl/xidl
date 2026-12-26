use super::super::*;
use super::support::{COMMIT_A, COMMIT_C, FakeLockFetcher, LockFixture};
use crate::library::manifest::PluginRepo;
use crate::library::package::PackageStore;
use crate::library::{LibraryError, LibraryLoader};
use std::fs;
use std::sync::Arc;

#[test]
fn loader_uses_locked_commit_and_enforces_locked_mode() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let loaded = LockFixture::write_manifest(
        &proj,
        r#"
name = "proj"
version = "1.0.0"

[dependencies]
"timestamp" = { src = "github.com/xidl/timestamp", tag = "v1.2.3" }

[plugins]
docs = "community/xidl-http-docs@0.3.0"
"#,
    );

    let (fetcher, dep_state) = FakeLockFetcher::new(&[("timestamp", "v1.2.3", COMMIT_A)]);
    let pkg_root = temp.path().join("pkg");

    match LibraryLoader::with_packages(PackageStore::with_root(
        pkg_root.clone(),
        Box::new(FakeLockFetcher(Arc::clone(&dep_state))),
    ))
    .with_locked(true)
    .resolve(std::slice::from_ref(&proj))
    .expect_err("missing lockfile under --locked")
    {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, loaded.lock_path());
            assert!(
                reason.contains("missing") && reason.contains("--locked"),
                "{reason}"
            );
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    let unlocked =
        LibraryLoader::with_packages(PackageStore::with_root(pkg_root.clone(), Box::new(fetcher)))
            .resolve(std::slice::from_ref(&proj))
            .expect("unlocked resolve");
    assert!(!unlocked.is_locked());
    assert_eq!(
        unlocked.mounts().get("timestamp"),
        Some(&pkg_root.join("github.com").join("timestamp-v1.2.3"))
    );

    Lockfile::new(
        vec![LockedDependency::new(
            "timestamp",
            "github.com/xidl/timestamp",
            "v1.2.3",
            COMMIT_C,
        )],
        Vec::new(),
    )
    .write_atomic(&loaded.lock_path())
    .expect("write lockfile");
    dep_state.fetches.lock().expect("clear").clear();

    let unlocked_with_lock = LibraryLoader::with_packages(PackageStore::with_root(
        pkg_root.clone(),
        Box::new(FakeLockFetcher(Arc::clone(&dep_state))),
    ))
    .resolve(std::slice::from_ref(&proj))
    .expect("unlocked resolve with sibling lockfile");
    assert!(!unlocked_with_lock.is_locked());
    assert_eq!(
        unlocked_with_lock.mounts().get("timestamp"),
        Some(
            &pkg_root
                .join("github.com")
                .join(format!("timestamp-{COMMIT_C}"))
        )
    );
    assert_eq!(
        *dep_state.fetches.lock().expect("fetches"),
        vec![format!("timestamp@{COMMIT_C}")]
    );

    match LibraryLoader::with_packages(PackageStore::with_root(
        pkg_root.clone(),
        Box::new(FakeLockFetcher(Arc::clone(&dep_state))),
    ))
    .with_locked(true)
    .resolve(std::slice::from_ref(&proj))
    .expect_err("locked resolve rejects missing plugin in xidl.lock")
    {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, loaded.lock_path());
            assert!(reason.contains("plugin `docs` is missing"), "{reason}");
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    Lockfile::new(
        vec![LockedDependency::new(
            "timestamp",
            "github.com/xidl/timestamp",
            "v1.2.3",
            COMMIT_C,
        )],
        vec![LockedPlugin::new(
            "docs",
            PluginRepo::community().canonical(),
            "xidl-http-docs",
            "v0.3.0",
        )],
    )
    .write_atomic(&loaded.lock_path())
    .expect("write complete lockfile");
    let locked = LibraryLoader::with_packages(PackageStore::with_root(
        pkg_root.clone(),
        Box::new(FakeLockFetcher(Arc::clone(&dep_state))),
    ))
    .with_locked(true)
    .resolve(std::slice::from_ref(&proj))
    .expect("locked resolve");
    assert!(locked.is_locked());
    assert_eq!(
        locked.mounts().get("timestamp"),
        Some(
            &pkg_root
                .join("github.com")
                .join(format!("timestamp-{COMMIT_C}"))
        )
    );

    let local_proj = temp.path().join("local-proj");
    let sibling = temp.path().join("sibling");
    fs::create_dir_all(&sibling).expect("sibling");
    fs::write(temp.path().join("tool"), "bin").expect("tool");
    LockFixture::write_manifest(
        &local_proj,
        r#"
name = "local-proj"
version = "1.0.0"

[dependencies]
"sibling" = { path = "../sibling" }

[plugins]
dev = { path = "../tool" }
"#,
    );
    let fetches_before = dep_state.fetches.lock().expect("fetches").len();
    let local_resolved = LibraryLoader::with_packages(PackageStore::with_root(
        pkg_root.clone(),
        Box::new(FakeLockFetcher(Arc::clone(&dep_state))),
    ))
    .with_locked(true)
    .resolve(std::slice::from_ref(&local_proj))
    .expect("local-only manifest succeeds under --locked");
    assert!(local_resolved.is_locked());
    assert_eq!(
        local_resolved.mounts().get("sibling"),
        Some(&sibling.canonicalize().expect("canonical sibling"))
    );
    assert_eq!(
        dep_state.fetches.lock().expect("fetches").len(),
        fetches_before
    );

    let plugin_proj = temp.path().join("plugin-proj");
    let plugin_loaded = LockFixture::write_manifest(
        &plugin_proj,
        r#"
name = "plugin-proj"
version = "1.0.0"

[plugins]
docs = "community/xidl-http-docs@0.3.0"
"#,
    );
    match LibraryLoader::with_packages(PackageStore::with_root(
        pkg_root,
        Box::new(FakeLockFetcher(dep_state)),
    ))
    .with_locked(true)
    .resolve(std::slice::from_ref(&plugin_proj))
    .expect_err("remote plugin without lockfile must fail under --locked")
    {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, plugin_loaded.lock_path());
            assert!(
                reason.contains("missing") && reason.contains("--locked"),
                "{reason}"
            );
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }
}
