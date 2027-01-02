#![cfg(feature = "gen-rust-jsonrpc")]

mod contracts;
mod cross_lang_parity;
mod harness;
mod harness_service;
mod harness_streams;
mod harness_unary;

use std::collections::HashMap;
use std::path::Path;

pub(crate) fn generate_rust_jsonrpc_file(
    source: &str,
    file_name: &str,
    props: HashMap<String, serde_json::Value>,
) -> String {
    let mut generator = xidlc::driver::Generator::new("rust-jsonrpc".to_string());
    let files = generator
        .generate_from_idl(source, Path::new(file_name), props)
        .expect("generate rust-jsonrpc");
    assert_eq!(
        files.len(),
        1,
        "rust-jsonrpc must emit a single merged Rust file per IDL unit"
    );
    let content = files[0].content().to_string();
    syn::parse_file(&content).expect("generated rust-jsonrpc output must parse as valid Rust");
    content
}
