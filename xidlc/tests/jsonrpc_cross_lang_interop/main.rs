//! Real cross-language TypeScript ↔ Go ↔ Rust ↔ OpenRPC JSON-RPC 2.0 interoperability suite.
#![cfg(all(
    feature = "gen-typescript-jsonrpc",
    feature = "gen-go-jsonrpc",
    feature = "gen-rust-jsonrpc",
    feature = "gen-openrpc"
))]

mod harness;
mod parity;
mod toolchain;

use harness::InteropWorkspace;
use parity::{CodegenBundle, ParityVerifier};

pub(crate) const FIXTURE_IDL: &str = include_str!("fixture.idl");

#[test]
fn cross_language_codegen_contract_matches_rust_jsonrpc_and_openrpc() {
    let bundle = CodegenBundle::generate(FIXTURE_IDL);
    ParityVerifier::new(&bundle).verify_all();
}

#[test]
fn live_cross_language_typescript_and_go_jsonrpc_wire_roundtrips() {
    let bundle = CodegenBundle::generate(FIXTURE_IDL);
    let workspace = InteropWorkspace::prepare(&bundle);
    workspace.verify_toolchains_and_live_roundtrips();
}
