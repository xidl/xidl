#![cfg(feature = "gen-go-jsonrpc")]

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use xidlc::driver::Generator;

const RUNTIME_IDL: &str = r#"
#pragma xidlc package rpcbench

enum OpKind {
    ADD,
    SUB
};

union Payload switch (long) {
    case 1: long num;
    case 2: string text;
};

struct CalcInput {
    long a;
    long b;
    OpKind kind;
    @optional string tag;
};

exception MathFailure {
    string reason;
    long offending;
};

module bench {
    interface Engine {
        @server_stream
        attribute string status;

        @oneway
        void record_note(in string note);

        long compute(in CalcInput input, out string summary) raises(MathFailure);

        Payload echo_union(in Payload value);

        @server_stream
        long ticker(in long count) raises(MathFailure);

        @client_stream
        long accumulate(in long delta) raises(MathFailure);

        @bidi_stream
        void chat(in string author, in string message, out string reply);
    };
};
"#;

const GO_ROUNDTRIP_TEST: &str = include_str!("go_jsonrpc_fixtures/roundtrip_test.go.txt");

#[test]
fn go_jsonrpc_generated_code_passes_gofmt_govet_and_roundtrip_gotest() {
    let files = Generator::new("go-jsonrpc".into())
        .generate_from_idl(
            RUNTIME_IDL,
            Path::new("rpcbench.idl"),
            HashMap::from([
                ("enable_metadata".into(), true.into()),
                ("enable_client".into(), true.into()),
                ("enable_server".into(), true.into()),
            ]),
        )
        .expect("generate go-jsonrpc");

    if Command::new("go").arg("version").output().is_err() {
        return;
    }

    let dir = tempfile::tempdir().expect("temp Go module dir");
    fs::write(dir.path().join("go.mod"), "module rpcbench\n\ngo 1.22\n").expect("write go.mod");
    for file in &files {
        fs::write(dir.path().join(file.path()), file.content()).expect("write generated Go file");
    }
    fs::write(dir.path().join("roundtrip_test.go"), GO_ROUNDTRIP_TEST)
        .expect("write Go roundtrip test");

    if let Ok(gofmt) = Command::new("gofmt")
        .args(["-l", "rpcbench.go", "rpcbench_jsonrpc.go"])
        .current_dir(dir.path())
        .output()
        && gofmt.status.success()
    {
        let unformatted = String::from_utf8_lossy(&gofmt.stdout);
        assert!(
            unformatted.trim().is_empty(),
            "generated Go files were not gofmt-clean: {unformatted}"
        );
    }

    let go_cache = dir.path().join("gocache");
    let vet = Command::new("go")
        .args(["vet", "./..."])
        .current_dir(dir.path())
        .env("GOCACHE", &go_cache)
        .output()
        .expect("run go vet");
    assert!(
        vet.status.success(),
        "go vet failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&vet.stdout),
        String::from_utf8_lossy(&vet.stderr)
    );

    let test_out = Command::new("go")
        .args(["test", "-v", "./..."])
        .current_dir(dir.path())
        .env("GOCACHE", &go_cache)
        .output()
        .expect("run go test");
    assert!(
        test_out.status.success(),
        "go test failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );
}
