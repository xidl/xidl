use super::*;

#[test]
fn parses_typescript_jsonrpc_aliases_and_defaults_to_client_and_server() {
    for alias in [
        "typescript-jsonrpc",
        "typescript_jsonrpc",
        "ts-jsonrpc",
        "ts_jsonrpc",
    ] {
        let cli = Cli::try_parse_from(["xidlc", "gen", alias, "demo.idl"])
            .expect("typescript-jsonrpc command should parse");
        let Command::Gen(args) = cli.command else {
            panic!("expected gen command");
        };
        let args = into_single(args);

        assert_eq!(args.lang, "typescript-jsonrpc");
        assert!(args.client);
        assert!(args.server);
    }

    let client_only =
        Cli::try_parse_from(["xidlc", "gen", "ts-jsonrpc", "--client", "demo.idl"]).expect("parse");
    let Command::Gen(args) = client_only.command else {
        panic!("expected gen command");
    };
    let args = into_single(args);
    assert!(args.client);
    assert!(!args.server);
}

#[test]
fn parses_go_jsonrpc_aliases_and_defaults_to_client_and_server() {
    for alias in [
        "go-jsonrpc",
        "go_jsonrpc",
        "golang-jsonrpc",
        "golang_jsonrpc",
    ] {
        let cli = Cli::try_parse_from(["xidlc", "gen", alias, "demo.idl"])
            .expect("go-jsonrpc command should parse");
        let Command::Gen(args) = cli.command else {
            panic!("expected gen command");
        };
        let args = into_single(args);

        assert_eq!(args.lang, "go-jsonrpc");
        assert!(args.client);
        assert!(args.server);
    }

    let client_only =
        Cli::try_parse_from(["xidlc", "gen", "go-jsonrpc", "--client", "demo.idl"]).expect("parse");
    let Command::Gen(args) = client_only.command else {
        panic!("expected gen command");
    };
    let args = into_single(args);
    assert!(args.client);
    assert!(!args.server);
}
