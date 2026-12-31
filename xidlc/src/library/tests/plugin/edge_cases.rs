//! Checksum, multi-manifest path, and archive edge-case coverage.

use super::super::support::write;
use super::support::{
    Harness, PAYLOAD, archive_name, cached, digest, exact, load_manifest, pack, pack_nested,
    plugin_err, requirement,
};
use crate::library::PluginRepo;
use crate::library::plugin::{
    Checksum, GithubPluginSource, PluginBindings, PluginDownload, PluginSource,
};
use std::fs;

#[test]
fn checksum_verify_accepts_known_nist_vector_and_certutil_format() {
    let dir = tempfile::tempdir().expect("checksum fixture");
    let file = dir.path().join("abc.bin");
    fs::write(&file, b"abc").expect("write vector");
    let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(digest(b"abc"), expected);
    Checksum::verify("docs", &file, &expected.to_ascii_uppercase(), "abc.bin")
        .expect("uppercase digest");
    let spaced = "SHA256 hash of abc.bin:\n\
                  BA 78 16 BF 8F 01 CF EA 41 41 40 DE 5D AE 22 23 \
                  B0 03 61 A3 96 17 7A 9C B4 10 FF 61 F2 00 15 AD\n";
    Checksum::verify("docs", &file, spaced, "abc.bin").expect("spaced multi-line digest");
}

#[test]
fn github_checksum_urls_try_stem_before_archive_suffix() {
    let source = GithubPluginSource::new();
    let unix = PluginDownload::new(
        PluginRepo::community(),
        "v0.3.0".to_string(),
        "xidl-http-docs-aarch64-apple-darwin.tar.gz".to_string(),
        "docs".to_string(),
    );
    assert_eq!(
        source.checksum_urls(&unix),
        vec![
            "https://github.com/xidl/xidl-community/releases/download/v0.3.0/\
             xidl-http-docs-aarch64-apple-darwin.sha256",
            "https://github.com/xidl/xidl-community/releases/download/v0.3.0/\
             xidl-http-docs-aarch64-apple-darwin.tar.gz.sha256",
        ]
    );

    let windows = PluginDownload::new(
        PluginRepo::community(),
        "v0.3.0".to_string(),
        "xidl-http-docs-x86_64-pc-windows-msvc.zip".to_string(),
        "docs".to_string(),
    );
    assert_eq!(
        source.checksum_urls(&windows),
        vec![
            "https://github.com/xidl/xidl-community/releases/download/v0.3.0/\
             xidl-http-docs-x86_64-pc-windows-msvc.sha256",
            "https://github.com/xidl/xidl-community/releases/download/v0.3.0/\
             xidl-http-docs-x86_64-pc-windows-msvc.zip.sha256",
        ]
    );
}

#[test]
fn checksum_sidecar_matches_named_archive_and_rejects_foreign_entry() {
    let bin = "xidl-http-docs";
    let bytes = pack(bin);
    let archive = archive_name(bin);
    let good = digest(&bytes);
    let other = "0".repeat(64);
    let multi_line = format!("{other}  other-target.tar.gz\n{good}  *{archive}\n");
    let harness = Harness::new("multi-sha", &[], bytes.clone(), &multi_line);
    let path = harness
        .ensure("docs", &exact(bin, "0.3.0"))
        .expect("matching entry in multi-line sidecar");
    assert_eq!(fs::read_to_string(path).expect("read plugin"), PAYLOAD);

    let wrong_name = format!("{good}  unrelated.tar.gz\n");
    let foreign = Harness::new("foreign-sha", &[], bytes, &wrong_name);
    let error = foreign
        .ensure("api-guide", &exact(bin, "0.3.0"))
        .expect_err("foreign sidecar filename must fail");
    let (name, reason) = plugin_err(error);
    assert_eq!(name, "api-guide");
    assert!(reason.contains("is not a SHA-256 digest"), "{reason}");
}

#[test]
fn sibling_relative_paths_agree_and_distinct_relative_paths_conflict() {
    let harness = Harness::new("relative-paths", &[], Vec::new(), "");
    let shared = harness.root.join("bin").join("tool");
    write(&shared, "shared");
    let left = load_manifest(
        &harness.root.join("left"),
        "docs = { path = \"../bin/tool\" }",
    );
    let right = load_manifest(
        &harness.root.join("right"),
        "docs = { path = \"../bin/tool\" }",
    );
    let bindings = PluginBindings::from_manifests(&[left, right]);

    let resolved = bindings
        .resolve(&harness.cache, "docs")
        .expect("same canonical target")
        .expect("declared plugin");
    assert_eq!(resolved, fs::canonicalize(&shared).expect("canonical tool"));
    assert!(
        bindings
            .resolve(&harness.cache, "rust")
            .expect("built-in")
            .is_none()
    );
    assert!(
        bindings
            .resolve(&harness.cache, "notes")
            .expect("undeclared")
            .is_none()
    );
    assert!(harness.fetches().is_empty());

    write(&harness.root.join("a/tool"), "left");
    write(&harness.root.join("b/tool"), "right");
    let a = load_manifest(&harness.root.join("a"), "docs = { path = \"tool\" }");
    let b = load_manifest(&harness.root.join("b"), "docs = { path = \"tool\" }");
    let conflict = PluginBindings::from_manifests(&[a.clone(), b.clone()])
        .resolve(&harness.cache, "docs")
        .expect_err("a/tool and b/tool must conflict");
    let (name, reason) = plugin_err(conflict);
    assert_eq!(name, "docs");
    assert!(reason.contains(&a.path().display().to_string()), "{reason}");
    assert!(reason.contains(&b.path().display().to_string()), "{reason}");
}

#[test]
fn requirement_without_matching_release_or_malformed_vv_tag_fails() {
    let harness = Harness::new("no-match", &["v0.1.0", "vv0.3.0"], Vec::new(), "");
    let error = harness
        .ensure("api-guide", &requirement("xidl-http-docs", "^0.3.0"))
        .expect_err("no matching release");
    let (name, reason) = plugin_err(error);
    assert_eq!(name, "api-guide");
    assert!(reason.contains("satisfies `^0.3.0`"), "{reason}");
    assert!(harness.fetches().is_empty());
}

#[test]
fn requirement_preserves_release_tag_without_v_prefix() {
    let bin = "xidl-http-docs";
    let bytes = pack(bin);
    let harness = Harness::new("no-v-tag", &["0.3.4"], bytes.clone(), &digest(&bytes));
    let path = harness
        .ensure("docs", &requirement(bin, "^0.3.0"))
        .expect("install non-v tag");
    assert_eq!(
        path,
        cached(&harness.root, &PluginRepo::community(), "0.3.4", bin)
    );
    assert_eq!(harness.fetches()[0].tag, "0.3.4");
}

#[test]
fn corrupt_archive_with_valid_checksum_fails_and_cleans_staging() {
    let bytes = b"not a tar archive".to_vec();
    let harness = Harness::new("corrupt", &[], bytes.clone(), &digest(&bytes));
    let error = harness
        .ensure("api-guide", &exact("xidl-http-docs", "0.3.0"))
        .expect_err("corrupt tar");
    let (name, reason) = plugin_err(error);
    assert_eq!(name, "api-guide");
    assert!(reason.contains("cannot extract"), "{reason}");
    let installed = cached(
        &harness.root,
        &PluginRepo::community(),
        "v0.3.0",
        "xidl-http-docs",
    );
    assert!(!installed.exists());
    let tag_dir = installed.parent().expect("tag dir");
    assert_eq!(fs::read_dir(tag_dir).expect("read tag dir").count(), 0);
}

#[test]
fn nested_binary_in_archive_is_discovered_and_installed() {
    let bin = "xidl-http-docs";
    let bytes = pack_nested("xidl-http-docs-0.3.0/bin", bin);
    let harness = Harness::new("nested", &[], bytes.clone(), &digest(&bytes));
    let path = harness
        .ensure("docs", &exact(bin, "0.3.0"))
        .expect("install nested binary");
    assert_eq!(
        path,
        cached(&harness.root, &PluginRepo::community(), "v0.3.0", bin)
    );
    assert_eq!(fs::read_to_string(&path).expect("read plugin"), PAYLOAD);
}

#[test]
fn checksum_parse_sidecar_handles_cross_platform_paths_and_rejects_invalid_entries() {
    struct MinimalSource;
    impl PluginSource for MinimalSource {
        fn release_tags(
            &self,
            _repo: &PluginRepo,
        ) -> Result<Vec<String>, crate::library::LibraryError> {
            Ok(Vec::new())
        }

        fn fetch(
            &self,
            request: &PluginDownload,
        ) -> Result<crate::library::PluginArchive, crate::library::LibraryError> {
            Err(crate::library::LibraryError::Plugin {
                name: request.plugin().to_string(),
                reason: "unused".to_string(),
            })
        }
    }

    let valid = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let windows_label = "xidl-http-docs-x86_64-pc-windows-msvc.zip";
    let unix_label = "xidl-http-docs-x86_64-unknown-linux-musl.tar.gz";

    for (label, sidecar) in [
        (
            windows_label,
            format!("{}  dist\\{windows_label}\r\n", valid.to_ascii_uppercase()),
        ),
        (windows_label, format!("{valid} *{windows_label}\n")),
        (windows_label, format!("{valid} *dist\\{windows_label}\r\n")),
        (unix_label, format!("{valid}  dist/{unix_label}\n")),
        (unix_label, format!("{valid}\n")),
    ] {
        let parsed =
            Checksum::parse_sidecar_digest("docs", &sidecar, label).expect("parse valid sidecar");
        assert_eq!(parsed, valid, "{sidecar:?}");
    }

    for invalid in [
        format!("{valid}  dist\\\n"),
        format!("{valid}  dist/\n"),
        format!("{valid}  other.zip\n"),
        String::new(),
        format!("{valid}a  {windows_label}\n"),
        format!("{}  {windows_label}\n", "g".repeat(64)),
    ] {
        let error = Checksum::parse_sidecar_digest("docs", &invalid, windows_label)
            .expect_err("invalid sidecar must fail");
        let (name, reason) = plugin_err(error);
        assert_eq!(name, "docs");
        assert!(
            reason.contains("is not a SHA-256 digest") && reason.contains(windows_label),
            "{reason}"
        );
    }

    let source = MinimalSource;
    let repo = PluginRepo::community();
    assert!(
        source
            .release_assets(&repo, "v0.3.0")
            .expect("default release_assets")
            .is_empty()
    );
    let err = source
        .fetch_asset_text(&repo, "v0.3.0", "file.sha256")
        .expect_err("default fetch_asset_text must error");
    let (name, reason) = plugin_err(err);
    assert_eq!(name, repo.slug());
    assert!(
        reason.contains("file.sha256") && reason.contains("v0.3.0"),
        "{reason}"
    );
}
