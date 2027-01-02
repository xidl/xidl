use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::generate_rust_jsonrpc_file;
use crate::harness_service::HARNESS_SERVICE_SRC;
use crate::harness_streams::HARNESS_STREAMS_SRC;
use crate::harness_unary::HARNESS_UNARY_SRC;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn harness_target_dir(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("rust-jsonrpc-parity-harness")
}

#[test]
fn rust_jsonrpc_generated_edition_2024_passes_strict_clippy_and_executes_wire_parity_suite() {
    let core_idl = r#"
        struct GlobalPing {
            string nonce;
        };

        @deprecated
        struct LegacyToken {
            string raw;
        };

        module finance {
            enum Currency {
                USD,
                CNY
            };

            struct BaseRecord {
                string id;
            };

            struct LedgerEntry : BaseRecord {
                long cents;
                Currency currency;
                @optional string memo;
                string<32> tag_hint;
            };

            struct VoidNote {
                string reason;
            };

            @discriminator("kind")
            union LedgerEvent switch (long) {
                case 1:
                    LedgerEntry posted;
                case 2:
                    VoidNote voided;
            };

            typedef sequence<string, 4> TagList;

            exception EntryNotFound {
                string entry_id;
                @optional string hint;
            };

            exception TransientHint {
                @optional string retry_after;
            };

            exception EmptyFault {};

            module v1 {
                struct LedgerEntry {
                    string local_only;
                };

                interface LedgerService;

                /// Core JSON-RPC ledger contract.
                interface LedgerService {
                    ::GlobalPing ping();

                    ::finance::LedgerEntry get_entry(
                        @name("entryId") in string entry_id,
                        @optional in boolean include_memo
                    ) raises(EntryNotFound, TransientHint, EmptyFault);

                    long adjust_balance(
                        in string account_id,
                        inout long delta_cents,
                        out string receipt_id,
                        @optional out string audit_note
                    );

                    void single_out_only(
                        in string seed,
                        @optional out string token
                    );

                    @oneway
                    void publish_event(in ::finance::LedgerEvent event);

                    @notification
                    void record_audit(in string actor, in TagList tags);

                    @name("ledger.customEcho")
                    string match(
                        in string type,
                        in string gen,
                        in string self,
                        in string super,
                        in string crate,
                        in string params,
                        in string io,
                        in string endpoint
                    );

                    @deprecated
                    LegacyToken read_legacy(in LegacyToken input);

                    @server_stream
                    ::finance::LedgerEntry stream_entries(
                        in string io,
                        in string endpoint,
                        @optional in long limit
                    );

                    @server_stream
                    void stream_deltas(in string account_id, out long delta_cents);

                    @server_stream
                    void stream_raw(in string topic);

                    @client_stream
                    long upload_entries(in string line);

                    @bidi_stream
                    void live_sync(in string inbound, out string outbound);

                    readonly attribute string region;

                    @server_stream
                    attribute string active_mode;
                };

                interface EmptyContract {};

                interface match {
                    string gen(in string type);
                };
            };
        };
    "#;

    let generated_core = generate_rust_jsonrpc_file(core_idl, "core_contract.idl", HashMap::new());
    let role_idl =
        "interface RoleProbe { string echo(in string msg); @oneway void fire(in string tag); };";
    let generated_client_only = generate_rust_jsonrpc_file(
        role_idl,
        "client_only.idl",
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(true)),
            ("enable_server".to_string(), serde_json::Value::Bool(false)),
        ]),
    );
    let generated_server_only = generate_rust_jsonrpc_file(
        role_idl,
        "server_only.idl",
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(false)),
            ("enable_server".to_string(), serde_json::Value::Bool(true)),
        ]),
    );

    // Also generate every shared OpenRPC fixture to verify all compile cleanly in Edition 2024.
    let openrpc_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/openrpc");
    let mut extra_modules = vec![
        ("client_only".to_string(), generated_client_only),
        ("server_only".to_string(), generated_server_only),
    ];
    for fixture_name in [
        "simple",
        "attribute",
        "direction",
        "stream",
        "struct_inheritance",
    ] {
        let path = openrpc_dir.join(format!("{fixture_name}.idl"));
        let idl_src = fs::read_to_string(&path).expect("read openrpc fixture");
        let rs_src =
            generate_rust_jsonrpc_file(&idl_src, &format!("{fixture_name}.idl"), HashMap::new());
        extra_modules.push((fixture_name.to_string(), rs_src));
    }

    let root = workspace_root();
    let target_dir = harness_target_dir(&root);
    // Use a deterministic project directory inside `target/rust-jsonrpc-parity-harness`
    // so Cargo reuses the exact `PackageId` metadata fingerprint instead of leaking
    // orphaned hashed test binaries across runs.
    let proj_dir = target_dir.join("harness-crate");
    let _ = fs::remove_dir_all(proj_dir.join("src"));
    let _ = fs::remove_dir_all(proj_dir.join("tests"));
    let proj = proj_dir.as_path();
    fs::create_dir_all(proj.join("src")).expect("create src dir");
    fs::create_dir_all(proj.join("tests")).expect("create tests dir");

    fs::copy(root.join("Cargo.lock"), proj.join("Cargo.lock")).expect("copy workspace Cargo.lock");

    let xidl_jsonrpc_path = root.join("crates/xidl-jsonrpc");
    let cargo_toml = format!(
        r#"[package]
name = "rust-jsonrpc-parity-harness"
version = "0.1.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
async-stream = "0.3"
async-trait = "0.1.89"
serde = {{ version = "1", features = ["derive"] }}
serde_json = "1.0"
tokio = {{ version = "1.49.0", features = ["macros", "rt-multi-thread", "sync", "time", "io-util"] }}
xidl-jsonrpc = {{ path = {:?}, default-features = false, features = ["tokio"] }}
"#,
        xidl_jsonrpc_path.to_string_lossy()
    );
    fs::write(proj.join("Cargo.toml"), cargo_toml).expect("write Cargo.toml");

    fs::write(proj.join("src/core_contract.rs"), &generated_core).expect("write core_contract.rs");

    let mut lib_rs = String::from("pub mod core_contract;\n");
    for (mod_name, rs_src) in &extra_modules {
        fs::write(proj.join("src").join(format!("{mod_name}.rs")), rs_src)
            .expect("write fixture module");
        lib_rs.push_str(&format!("pub mod {mod_name};\n"));
    }
    fs::write(proj.join("src/lib.rs"), lib_rs).expect("write lib.rs");

    let integration_test = [HARNESS_SERVICE_SRC, HARNESS_UNARY_SRC, HARNESS_STREAMS_SRC].join("\n");
    fs::write(proj.join("tests/wire_parity.rs"), integration_test).expect("write integration test");

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());

    let clippy_probe = Command::new(&cargo)
        .args(["clippy", "--version"])
        .output()
        .expect("probe cargo clippy availability for generated edition 2024 crate");
    if clippy_probe.status.success() {
        let clippy = Command::new(&cargo)
            .args([
                "clippy",
                "--offline",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ])
            .current_dir(proj)
            .env("CARGO_TARGET_DIR", &target_dir)
            .output()
            .expect("run cargo clippy on generated edition 2024 crate");
        assert!(
            clippy.status.success(),
            "generated Rust Edition 2024 failed strict clippy:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&clippy.stdout),
            String::from_utf8_lossy(&clippy.stderr)
        );
    }

    let test_out = Command::new(&cargo)
        .args(["test", "--offline"])
        .current_dir(proj)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .expect("run cargo test on generated edition 2024 crate");
    assert!(
        test_out.status.success(),
        "generated Rust Edition 2024 end-to-end wire parity test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );
}
