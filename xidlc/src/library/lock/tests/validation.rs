use super::super::*;
use super::support::{COMMIT_A, COMMIT_B, FakeLockFetcher, FakeLockPluginSource, LockFixture};
use crate::library::LibraryError;
use crate::library::manifest::Dependency;
use crate::library::package::PackageStore;
use crate::library::plugin::PluginCache;
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn check_detects_missing_extra_and_changed_entries() {
    let temp = tempfile::tempdir().expect("temp dir");
    let proj = temp.path().join("proj");
    let base_manifest = r#"
name = "proj"
version = "1.0.0"

[dependencies]
"timestamp" = { src = "github.com/xidl/timestamp", tag = "v1.2.3" }

[plugins]
docs = "community/xidl-http-docs@0.3.0"
schema = "community/xidl-json-schema@^0.3.0"
custom = { src = "github.com/acme/xidl-custom", tag = "v1.0.0" }
"#;
    let loaded = LockFixture::write_manifest(&proj, base_manifest);
    let (fetcher, _) = FakeLockFetcher::new(&[("timestamp", "v1.2.3", COMMIT_A)]);
    let (source, plugin_state) = FakeLockPluginSource::new(&["v0.3.0"]);
    plugin_state.register_archive("v0.3.0", "xidl-http-docs", "docs");
    plugin_state.register_archive("v0.3.0", "xidl-json-schema", "schema");
    plugin_state.register_archive("v1.0.0", "xidl-custom", "custom");
    let resolver = LockResolver::with_stores(
        PackageStore::with_root(temp.path().join("pkg"), Box::new(fetcher)),
        PluginCache::with_root(temp.path().join("plugins"), Box::new(source)),
    );

    match resolver.check(&loaded).expect_err("missing lockfile") {
        LibraryError::Lockfile { path, reason } => {
            assert_eq!(path, loaded.lock_path());
            assert!(reason.contains("missing"), "{reason}");
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }

    resolver.lock(&loaded).expect("seed lockfile");
    resolver.check(&loaded).expect("clean lockfile");

    let cases = [
        (
            "changed dependency src",
            base_manifest.replace("github.com/xidl/timestamp", "github.com/other/timestamp"),
            &["source changed"][..],
        ),
        (
            "changed dependency tag",
            base_manifest.replace("v1.2.3", "v1.2.4"),
            &["reference changed"][..],
        ),
        (
            "added dependency",
            base_manifest.replace(
                "[plugins]",
                "\"extra\" = { src = \"github.com/xidl/extra\", tag = \"v1.0.0\" }\n\n[plugins]",
            ),
            &["dependency `extra` is missing"][..],
        ),
        (
            "removed dependency",
            base_manifest.replace(
                "\"timestamp\" = { src = \"github.com/xidl/timestamp\", tag = \"v1.2.3\" }",
                "",
            ),
            &["not a Git dependency"][..],
        ),
        (
            "changed exact plugin version",
            base_manifest.replace("@0.3.0", "@0.3.1"),
            &["does not match pinned version"][..],
        ),
        (
            "changed community binary",
            base_manifest.replace("xidl-http-docs", "xidl-other-docs"),
            &["binary changed"][..],
        ),
        (
            "changed semver pin",
            base_manifest.replace("@^0.3.0", "@^0.4.0"),
            &["does not satisfy requirement"][..],
        ),
        (
            "changed github plugin repo",
            base_manifest.replace(
                "github.com/acme/xidl-custom",
                "github.com/other/xidl-custom",
            ),
            &["repo changed"][..],
        ),
        (
            "changed github plugin tag",
            base_manifest.replace("tag = \"v1.0.0\"", "tag = \"v1.1.0\""),
            &["tag changed"][..],
        ),
        (
            "changed github plugin bin",
            base_manifest.replace(
                "tag = \"v1.0.0\"",
                "tag = \"v1.0.0\", bin = \"xidl-renamed\"",
            ),
            &["binary changed"][..],
        ),
        (
            "added plugin",
            format!("{base_manifest}extra-plugin = \"community/xidl-extra@0.1.0\"\n"),
            &["plugin `extra-plugin` is missing"][..],
        ),
        (
            "removed plugin",
            base_manifest.replace("docs = \"community/xidl-http-docs@0.3.0\"", ""),
            &["not a remote plugin"][..],
        ),
        (
            "multiple drifts reported together",
            base_manifest
                .replace("v1.2.3", "v1.2.4")
                .replace("@0.3.0", "@0.3.1"),
            &["reference changed", "does not match pinned version"][..],
        ),
    ];

    for (label, manifest_text, expected_parts) in cases {
        let mutated = LockFixture::write_manifest(&proj, &manifest_text);
        match resolver.check(&mutated).expect_err(label) {
            LibraryError::Lockfile { path, reason } => {
                assert_eq!(path, mutated.lock_path(), "{label}");
                for expected in expected_parts {
                    assert!(
                        reason.contains(expected),
                        "{label}: expected `{expected}` in `{reason}`"
                    );
                }
            }
            other => panic!("{label}: expected LibraryError::Lockfile, got {other:?}"),
        }
    }
}

#[test]
fn lockfile_round_trips_and_normalizes_order_and_case() {
    let sha256_commit = "A".repeat(64);
    let dep_z = LockedDependency::new("zeta", "github.com/x/z", "v1.0.0", &sha256_commit);
    let dep_a = LockedDependency::new("alpha", "github.com/x/a", "v2.0.0", COMMIT_B);
    let mut plugin = LockedPlugin::new(
        "docs",
        "github.com/xidl/xidl-community",
        "xidl-http-docs",
        "v0.3.0",
    )
    .with_checksums(BTreeMap::from([(
        "x86_64-unknown-linux-musl".to_string(),
        "B".repeat(64),
    )]));
    plugin.insert_checksum("aarch64-apple-darwin", "C".repeat(64));

    let lockfile = Lockfile::new(vec![dep_z, dep_a], vec![plugin]);
    let toml = lockfile.to_toml(Path::new("xidl.lock")).expect("serialize");
    let reparsed = Lockfile::parse(Path::new("xidl.lock"), &toml).expect("reparse");

    assert_eq!(reparsed, lockfile);
    assert_eq!(
        reparsed
            .dependencies()
            .iter()
            .map(|d| d.name())
            .collect::<Vec<_>>(),
        ["alpha", "zeta"]
    );
    assert_eq!(
        reparsed.dependency("zeta").expect("zeta").commit(),
        "a".repeat(64)
    );
    assert_eq!(
        reparsed
            .plugin("docs")
            .expect("docs")
            .checksum_for("x86_64-unknown-linux-musl"),
        Some("b".repeat(64).as_str())
    );
    assert_eq!(
        reparsed
            .plugin("docs")
            .expect("docs")
            .checksum_for("aarch64-apple-darwin"),
        Some("c".repeat(64).as_str())
    );

    let empty = Lockfile::parse(Path::new("xidl.lock"), "version = 1\n").expect("empty lock");
    assert!(empty.dependencies().is_empty());
    assert!(empty.plugins().is_empty());
}

#[test]
fn lockfile_parser_rejects_malformed_and_invalid_entries() {
    let path = Path::new("xidl.lock");
    let non_hex_40 = "g".repeat(40);
    let duplicate_dep = format!(
        concat!(
            "version = 1\n",
            "[[dependencies]]\nname = \"a\"\nsrc = \"github.com/x/a\"\n",
            "reference = \"v1\"\ncommit = \"{0}\"\n",
            "[[dependencies]]\nname = \"a\"\nsrc = \"github.com/x/a\"\n",
            "reference = \"v1\"\ncommit = \"{0}\"\n",
        ),
        COMMIT_A
    );
    let non_hex_commit = format!(
        concat!(
            "version = 1\n",
            "[[dependencies]]\nname = \"a\"\nsrc = \"github.com/x/a\"\n",
            "reference = \"v1\"\ncommit = \"{}\"\n",
        ),
        non_hex_40
    );
    let empty_dep_name = format!(
        concat!(
            "version = 1\n",
            "[[dependencies]]\nname = \" \"\nsrc = \"github.com/x/a\"\n",
            "reference = \"v1\"\ncommit = \"{}\"\n",
        ),
        COMMIT_A
    );
    let empty_dep_src = format!(
        concat!(
            "version = 1\n",
            "[[dependencies]]\nname = \"a\"\nsrc = \"\"\n",
            "reference = \"v1\"\ncommit = \"{}\"\n",
        ),
        COMMIT_A
    );
    let empty_dep_ref = format!(
        concat!(
            "version = 1\n",
            "[[dependencies]]\nname = \"a\"\nsrc = \"github.com/x/a\"\n",
            "reference = \" \"\ncommit = \"{}\"\n",
        ),
        COMMIT_A
    );

    let plugin_header = concat!(
        "version = 1\n[[plugins]]\nname = \"p\"\n",
        "repo = \"github.com/x/p\"\nbin = \"xidl-p\"\ntag = \"v1.0.0\"\n[plugins.checksums]\n",
    );
    let empty_triple_sha = format!("{plugin_header}\"\" = \"{}\"\n", "a".repeat(64));
    let non_hex_64_sha = format!(
        "{plugin_header}aarch64-apple-darwin = \"{}\"\n",
        "g".repeat(64)
    );
    let short_sha = format!("{plugin_header}aarch64-apple-darwin = \"not-sha\"\n");

    let invalid_cases: [(&str, &str, &str); 18] = [
        ("bad toml", "version = [", "cannot parse TOML"),
        ("version 0", "version = 0\n", "unsupported lockfile version"),
        ("version 2", "version = 2\n", "unsupported lockfile version"),
        (
            "unknown field",
            "version = 1\nextra = true\n",
            "cannot parse TOML",
        ),
        (
            "short commit",
            concat!(
                "version = 1\n[[dependencies]]\nname = \"a\"\nsrc = \"github.com/x/a\"\n",
                "reference = \"v1\"\ncommit = \"deadbeef\"\n",
            ),
            "invalid commit",
        ),
        ("non-hex 40-char commit", &non_hex_commit, "invalid commit"),
        ("empty dep name", &empty_dep_name, "empty `name`"),
        ("empty dep src", &empty_dep_src, "empty `src`"),
        ("empty dep reference", &empty_dep_ref, "empty `reference`"),
        ("duplicate dep", &duplicate_dep, "duplicate dependency"),
        (
            "duplicate plugin",
            concat!(
                "version = 1\n[[plugins]]\nname = \"p\"\nrepo = \"github.com/x/p\"\n",
                "bin = \"xidl-p\"\ntag = \"v1.0.0\"\n",
                "[[plugins]]\nname = \"p\"\nrepo = \"github.com/x/p\"\n",
                "bin = \"xidl-p\"\ntag = \"v1.0.0\"\n",
            ),
            "duplicate plugin",
        ),
        (
            "empty plugin name",
            concat!(
                "version = 1\n[[plugins]]\nname = \"\"\nrepo = \"github.com/x/p\"\n",
                "bin = \"xidl-p\"\ntag = \"v1.0.0\"\n",
            ),
            "empty `name`",
        ),
        (
            "empty plugin repo",
            concat!(
                "version = 1\n[[plugins]]\nname = \"p\"\nrepo = \" \"\n",
                "bin = \"xidl-p\"\ntag = \"v1.0.0\"\n",
            ),
            "empty `repo`",
        ),
        (
            "unsafe plugin tag",
            concat!(
                "version = 1\n[[plugins]]\nname = \"p\"\nrepo = \"github.com/x/p\"\n",
                "bin = \"xidl-p\"\ntag = \"../evil\"\n",
            ),
            "invalid tag",
        ),
        (
            "unsafe plugin bin",
            concat!(
                "version = 1\n[[plugins]]\nname = \"p\"\nrepo = \"github.com/x/p\"\n",
                "bin = \"a/b\"\ntag = \"v1.0.0\"\n",
            ),
            "invalid binary",
        ),
        (
            "empty checksum triple",
            &empty_triple_sha,
            "empty checksum target triple",
        ),
        (
            "non-hex 64-char checksum",
            &non_hex_64_sha,
            "64-char SHA-256",
        ),
        ("invalid checksum", &short_sha, "64-char SHA-256"),
    ];

    for (label, text, expected) in invalid_cases {
        match Lockfile::parse(path, text).expect_err(label) {
            LibraryError::Lockfile {
                path: err_path,
                reason,
            } => {
                assert_eq!(err_path, path, "{label}");
                assert!(
                    reason.contains(expected),
                    "{label}: expected `{expected}` in `{reason}`"
                );
            }
            other => panic!("{label}: expected LibraryError::Lockfile, got {other:?}"),
        }
    }

    let missing = tempfile::tempdir()
        .expect("temp")
        .path()
        .join("missing.lock");
    match Lockfile::load(&missing).expect_err("missing lockfile load") {
        LibraryError::Lockfile {
            path: err_path,
            reason,
        } => {
            assert_eq!(err_path, missing);
            assert!(reason.contains("cannot read lockfile"), "{reason}");
        }
        other => panic!("expected LibraryError::Lockfile, got {other:?}"),
    }
}

#[test]
fn package_store_ensure_locked_rejects_path_dependency() {
    let temp = tempfile::tempdir().expect("temp dir");
    let pkg_root = temp.path().join("pkg");
    let store = PackageStore::with_root(pkg_root.clone(), Box::new(FakeLockFetcher::new(&[]).0));
    match store
        .ensure_locked("local", &Dependency::from_path("../local"), COMMIT_A)
        .expect_err("path dep cannot use ensure_locked")
    {
        LibraryError::Source { name, src, reason } => {
            assert_eq!(name, "local");
            assert_eq!(src, "../local");
            assert!(reason.contains("path dependencies"), "{reason}");
        }
        other => panic!("expected LibraryError::Source, got {other:?}"),
    }
    assert!(!pkg_root.exists());
}
