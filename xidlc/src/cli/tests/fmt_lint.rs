use super::*;

#[test]
fn lint_parses_full_protocol_and_deny_flags() {
    let cli = Cli::try_parse_from([
        "xidlc",
        "lint",
        "--deny",
        "warnings",
        "--full",
        "--protocol",
        "http",
        "--plugin",
        "custom",
        "api.idl",
    ])
    .expect("lint command with flags should parse");
    let Command::Lint(args) = cli.command else {
        panic!("expected lint command");
    };
    assert_eq!(args.format, lint::LintFormat::Text);
    let options = args.into_options();
    assert!(options.deny_warnings);
    assert!(options.full);
    assert_eq!(
        options.protocol,
        Some(xidl_parser::pipeline::HirProjectionKind::Http)
    );
    assert_eq!(options.plugins, vec!["custom".to_string()]);
    assert_eq!(options.files, vec![PathBuf::from("api.idl")]);

    for (raw, expected) in [
        ("jsonrpc", xidl_parser::pipeline::HirProjectionKind::JsonRpc),
        ("rpc", xidl_parser::pipeline::HirProjectionKind::Rpc),
    ] {
        let cli = Cli::try_parse_from(["xidlc", "lint", "--protocol", raw, "api.idl"])
            .expect("valid protocol should parse");
        let Command::Lint(args) = cli.command else {
            panic!("expected lint command");
        };
        assert_eq!(args.into_options().protocol, Some(expected));
    }

    for invalid in [
        vec!["xidlc", "lint", "--protocol", "grpc", "api.idl"],
        vec!["xidlc", "lint", "--deny", "errors", "api.idl"],
    ] {
        let err = Cli::try_parse_from(invalid).expect_err("invalid enum value must fail");
        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
    }
}

#[test]
fn lint_parses_output_format_values_and_rejects_unknown_format() {
    for (raw, expected) in [
        ("text", lint::LintFormat::Text),
        ("json", lint::LintFormat::Json),
        ("sarif", lint::LintFormat::Sarif),
    ] {
        let cli = Cli::try_parse_from(["xidlc", "lint", "--format", raw, "api.idl"])
            .expect("valid lint format should parse");
        let Command::Lint(args) = cli.command else {
            panic!("expected lint command");
        };
        assert_eq!(args.format, expected);
    }

    let err = Cli::try_parse_from(["xidlc", "lint", "--format", "xml", "api.idl"])
        .expect_err("unknown format must fail");
    assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
}

#[test]
fn fmt_parses_check_flag_and_rejects_inplace_conflict() {
    let cli = Cli::try_parse_from(["xidlc", "fmt", "--check", "a.idl", "b.idl"])
        .expect("fmt --check should parse");
    let Command::Fmt(args) = cli.command else {
        panic!("expected fmt command");
    };
    assert!(args.check);
    assert!(!args.inplace);
    assert_eq!(args.lang, fmt::FormatLang::Idl);
    assert_eq!(
        args.files,
        vec![PathBuf::from("a.idl"), PathBuf::from("b.idl")]
    );

    let rust_cli = Cli::try_parse_from(["xidlc", "fmt", "--check", "-l", "rs", "lib.rs"])
        .expect("fmt --check -l rs should parse");
    let Command::Fmt(args) = rust_cli.command else {
        panic!("expected fmt command");
    };
    assert!(args.check);
    assert_eq!(args.lang, fmt::FormatLang::Rust);

    for conflicting in [
        ["xidlc", "fmt", "--check", "--inplace", "a.idl"],
        ["xidlc", "fmt", "--check", "-i", "a.idl"],
    ] {
        let err = Cli::try_parse_from(conflicting).expect_err("--check and --inplace conflict");
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
    }
}
