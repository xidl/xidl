//! Toolchain cache tests.

use super::support::*;
use crate::library::*;
use semver::VersionReq;
#[test]
fn toolchain_keeps_the_current_binary_inside_the_range() {
    let root = temp_dir("toolchain-current");
    let source = FakeSource::default();
    let toolchain = Toolchain::with_root(root.clone(), Box::new(FakeSource::default()));

    let binary = toolchain
        .ensure(&VersionReq::parse(">=0.0.1").unwrap())
        .unwrap();

    assert!(binary.is_none());
    assert!(source.installed.borrow().is_empty());
    cleanup(root);
}

#[test]
fn toolchain_installs_a_matching_release() {
    let root = temp_dir("toolchain-install");
    let toolchain = Toolchain::with_root(root.clone(), Box::new(FakeSource::default()));

    let binary = toolchain
        .ensure(&VersionReq::parse(">=9.0.0, <10").unwrap())
        .unwrap()
        .expect("a toolchain should be installed");

    assert_eq!(
        binary,
        root.join("9.9.9")
            .join(crate::library::toolchain::binary_file_name())
    );
    assert!(binary.is_file());
    cleanup(root);
}

#[test]
fn toolchain_reuses_an_installed_release() {
    let root = temp_dir("toolchain-cached");
    let installed = root.join("9.9.9");
    write(
        &installed.join(crate::library::toolchain::binary_file_name()),
        "stub",
    );
    let source = FakeSource::default();
    let toolchain = Toolchain::with_root(root.clone(), Box::new(source));

    let binary = toolchain
        .ensure(&VersionReq::parse(">=9.0.0, <10").unwrap())
        .unwrap();

    assert_eq!(
        binary,
        Some(installed.join(crate::library::toolchain::binary_file_name()))
    );
    cleanup(root);
}

#[test]
fn toolchain_reports_platform_targets() {
    let known = crate::library::toolchain::KNOWN_TARGET_TRIPLES;
    let unique: std::collections::BTreeSet<&str> = known.iter().copied().collect();
    assert_eq!(
        unique.len(),
        known.len(),
        "KNOWN_TARGET_TRIPLES has duplicates"
    );
    assert!(
        known.iter().all(|triple| triple.split('-').count() >= 3),
        "malformed triple in {known:?}"
    );

    let supported_host = cfg!(all(
        any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ),
        any(target_arch = "x86_64", target_arch = "aarch64")
    ));
    match crate::library::toolchain::target_triple() {
        Ok(triple) => {
            assert!(
                supported_host,
                "unexpected Ok({triple}) on unsupported host"
            );
            assert!(known.contains(&triple), "unknown triple {triple}");
            assert!(
                triple.starts_with(std::env::consts::ARCH),
                "triple `{triple}` does not match arch `{}`",
                std::env::consts::ARCH
            );
            assert_eq!(triple.contains("windows"), cfg!(windows));
            assert_eq!(triple.contains("apple-darwin"), cfg!(target_os = "macos"));
            assert_eq!(triple.contains("linux"), cfg!(target_os = "linux"));
        }
        Err(LibraryError::Toolchain {
            requirement,
            reason,
        }) => {
            assert!(!supported_host, "supported host failed: {reason}");
            assert_eq!(requirement, "*");
            let host = format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH);
            assert!(reason.contains(&host), "error must name {host}: {reason}");
        }
        Err(other) => panic!("expected LibraryError::Toolchain, got {other:?}"),
    }
}
