use super::*;

#[cfg(feature = "gen-mcp")]
#[test]
fn parses_gen_mcp_subcommand_and_rejects_unsupported_flags() {
    let cli = Cli::try_parse_from([
        "xidlc",
        "gen",
        "-o",
        "out",
        "--api-version",
        "v1",
        "mcp",
        "demo.idl",
    ])
    .expect("mcp command should parse");
    let Command::Gen(args) = cli.command else {
        panic!("expected gen command");
    };
    let args = into_single(args);

    assert_eq!(args.lang, "mcp");
    assert_eq!(args.out_dir, "out");
    assert_eq!(args.api_version.as_deref(), Some("v1"));
    assert_eq!(args.files, vec![PathBuf::from("demo.idl")]);
    assert!(!args.client);
    assert!(args.server);
    assert!(!args.mock);
    assert!(args.target_props.is_empty());

    for flag in ["--client", "--server", "--mock", "--version"] {
        let mut argv = vec!["xidlc", "gen", "mcp", flag];
        if flag == "--version" {
            argv.push("3.1");
        }
        argv.push("demo.idl");
        let err = Cli::try_parse_from(argv).expect_err("mcp must reject unsupported flag");
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::UnknownArgument,
            "unexpected error for {flag}: {err}"
        );
    }
}
