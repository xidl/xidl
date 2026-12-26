//! CLI parsing tests for manifest multi-target `xidlc gen` mode.

use super::{Cli, Command, IdlcError, Parser, PathBuf, into_manifest, into_single};

#[test]
fn parses_manifest_mode_defaults_and_flags() {
    let cli = Cli::try_parse_from(["xidlc", "gen"]).expect("bare gen parses manifest mode");
    let Command::Gen(args) = cli.command else {
        panic!("expected gen command");
    };
    let request = into_manifest(args);
    assert_eq!(request.manifest, PathBuf::from("."));
    assert_eq!(request.out_dir, None);
    assert!(!request.dry_run);
    assert!(request.targets.is_empty());
    assert_eq!(request.api_version, None);
    assert_eq!(request.api_versions, None);

    let cli = Cli::try_parse_from([
        "xidlc",
        "gen",
        "-m",
        "contracts/xidl.toml",
        "-o",
        "build",
        "--dry-run",
        "--target",
        "rust-axum",
        "--target",
        "openapi",
        "--api-version",
        "v1",
    ])
    .expect("manifest mode with flags parses");
    let Command::Gen(args) = cli.command else {
        panic!("expected gen command");
    };
    let request = into_manifest(args);
    assert_eq!(request.manifest, PathBuf::from("contracts/xidl.toml"));
    assert_eq!(request.out_dir, Some(PathBuf::from("build")));
    assert!(request.dry_run);
    assert_eq!(request.targets, vec!["rust-axum", "openapi"]);
    assert_eq!(request.api_version.as_deref(), Some("v1"));
    assert_eq!(request.api_versions, None);

    let cli = Cli::try_parse_from(["xidlc", "gen", "--api-versions", "*"])
        .expect("manifest mode api-versions parses");
    let Command::Gen(args) = cli.command else {
        panic!("expected gen command");
    };
    let request = into_manifest(args);
    assert_eq!(request.api_versions.as_deref(), Some("*"));
}

#[test]
fn supports_global_out_dir_after_lang_subcommand() {
    let cli = Cli::try_parse_from(["xidlc", "gen", "rust", "-o", "out", "demo.idl"])
        .expect("global out-dir after subcommand parses");
    let Command::Gen(args) = cli.command else {
        panic!("expected gen command");
    };
    let args = into_single(args);

    assert_eq!(args.lang, "rust");
    assert_eq!(args.out_dir, "out");
    assert_eq!(args.files, vec![PathBuf::from("demo.idl")]);
}

#[test]
fn rejects_manifest_and_target_flags_with_lang_or_external_subcommand() {
    for (argv, needle) in [
        (
            vec![
                "xidlc",
                "gen",
                "--manifest",
                "xidl.toml",
                "rust",
                "demo.idl",
            ],
            "`--manifest` cannot be combined with a `<lang>` subcommand",
        ),
        (
            vec!["xidlc", "gen", "--target", "rust", "rust", "demo.idl"],
            "`--target` can only be used in manifest mode",
        ),
        (
            vec![
                "xidlc",
                "gen",
                "--manifest",
                "xidl.toml",
                "docs",
                "demo.idl",
            ],
            "`--manifest` cannot be combined with a `<lang>` subcommand",
        ),
        (
            vec!["xidlc", "gen", "--target", "docs", "docs", "demo.idl"],
            "`--target` can only be used in manifest mode",
        ),
    ] {
        let cli = Cli::try_parse_from(argv).expect("parses before semantic check");
        let Command::Gen(args) = cli.command else {
            panic!("expected gen command");
        };
        let err = args
            .into_plan()
            .expect_err("manifest-only flag with subcommand must fail");
        assert!(
            matches!(&err, IdlcError::Fmt(msg) if msg.contains(needle)),
            "{err:?}"
        );
    }

    for argv in [
        vec![
            "xidlc",
            "gen",
            "rust",
            "--manifest",
            "xidl.toml",
            "demo.idl",
        ],
        vec!["xidlc", "gen", "rust", "--target", "rust", "demo.idl"],
    ] {
        let err = Cli::try_parse_from(argv).expect_err("subcommand must reject manifest flag");
        assert_eq!(err.kind(), clap::error::ErrorKind::UnknownArgument);
    }

    let conflict =
        Cli::try_parse_from(["xidlc", "gen", "--api-version", "v1", "--api-versions", "*"])
            .expect_err("conflicting api version flags must fail in manifest mode");
    assert_eq!(conflict.kind(), clap::error::ErrorKind::ArgumentConflict);
}
