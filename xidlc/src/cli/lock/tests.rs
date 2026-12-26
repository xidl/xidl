use super::super::generate::GenPlan;
use super::super::{Cli, Command};
use clap::Parser;
use clap::error::ErrorKind;
use std::path::PathBuf;

#[test]
fn lock_parses_default_check_update_and_rejects_invalid_args() {
    for (argv, check, update, expected_path) in [
        (&["xidlc", "lock"][..], false, false, "."),
        (&["xidlc", "lock", "--check", "idl"][..], true, false, "idl"),
        (
            &["xidlc", "lock", "--update", "idl/xidl.toml"][..],
            false,
            true,
            "idl/xidl.toml",
        ),
    ] {
        let Command::Lock(args) = Cli::try_parse_from(argv).expect("parse lock").command else {
            panic!("expected lock command");
        };
        assert_eq!((args.check, args.update), (check, update));
        assert_eq!(args.path, PathBuf::from(expected_path));
    }

    for (argv, expected_kind) in [
        (
            &["xidlc", "lock", "--check", "--update"][..],
            ErrorKind::ArgumentConflict,
        ),
        (
            &["xidlc", "lock", "--locked"][..],
            ErrorKind::UnknownArgument,
        ),
        (&["xidlc", "lock", "a", "b"][..], ErrorKind::UnknownArgument),
    ] {
        let err = Cli::try_parse_from(argv).expect_err("invalid lock args must fail");
        assert_eq!(err.kind(), expected_kind);
    }
}

#[test]
fn gen_parses_global_locked_flag_before_and_after_target() {
    let cases: &[(&[&str], bool, &str)] = &[
        (&["xidlc", "gen", "hir", "demo.idl"], false, "hir"),
        (
            &["xidlc", "gen", "--locked", "hir", "demo.idl"],
            true,
            "hir",
        ),
        (
            &["xidlc", "gen", "hir", "--locked", "demo.idl"],
            true,
            "hir",
        ),
        (
            &["xidlc", "gen", "--locked", "docs", "demo.idl"],
            true,
            "docs",
        ),
    ];
    for (argv, expected_locked, expected_lang) in cases {
        let Command::Gen(args) = Cli::try_parse_from(*argv).expect("parse gen").command else {
            panic!("expected gen command");
        };
        assert_eq!(args.locked, *expected_locked);
        let GenPlan::Single {
            args: driver,
            locked,
            ..
        } = args.into_plan().expect("convert driver args")
        else {
            panic!("expected single target plan");
        };
        assert_eq!(locked, *expected_locked);
        assert_eq!(driver.lang, *expected_lang);
        assert_eq!(driver.files, vec![PathBuf::from("demo.idl")]);
    }
}

#[test]
fn gen_parses_locked_flag_in_manifest_mode() {
    let Command::Gen(args) =
        Cli::try_parse_from(["xidlc", "gen", "--locked", "-m", "idl/xidl.toml"])
            .expect("parse manifest locked gen")
            .command
    else {
        panic!("expected gen command");
    };
    let GenPlan::Manifest(request) = args.into_plan().expect("convert manifest plan") else {
        panic!("expected manifest plan");
    };
    assert!(request.locked);
    assert_eq!(request.manifest, PathBuf::from("idl/xidl.toml"));
}

#[cfg(feature = "gen-rust")]
#[test]
fn gen_parses_global_locked_flag_with_rust_target() {
    for (argv, expected_locked) in [
        (&["xidlc", "gen", "rust", "demo.idl"][..], false),
        (&["xidlc", "gen", "--locked", "rust", "demo.idl"][..], true),
        (&["xidlc", "gen", "rust", "--locked", "demo.idl"][..], true),
    ] {
        let Command::Gen(args) = Cli::try_parse_from(argv).expect("parse gen").command else {
            panic!("expected gen command");
        };
        assert_eq!(args.locked, expected_locked);
        let GenPlan::Single {
            args: driver,
            locked,
            ..
        } = args.into_plan().expect("convert driver args")
        else {
            panic!("expected single target plan");
        };
        assert_eq!(locked, expected_locked);
        assert_eq!(driver.lang, "rust");
        assert_eq!(driver.files, vec![PathBuf::from("demo.idl")]);
    }
}
