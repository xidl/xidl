use std::collections::HashMap;
use std::path::Path;
use xidlc::generate::rust_jsonrpc::generate;
use xidlc::jsonrpc::Artifact;

fn generate_rust_jsonrpc(source: &str) -> String {
    let typed = xidl_parser::parser::parser_text(source).expect("parse idl");
    let hir = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        Path::new("service.idl"),
    )
    .expect("lower hir");
    let doc = xidl_parser::jsonrpc_hir::project(&hir).expect("project jsonrpc hir");
    let artifacts = generate(doc, Path::new("service.idl"), HashMap::new()).expect("generate");
    artifacts
        .into_iter()
        .find_map(|artifact| match artifact {
            Artifact::File(file) if file.path == "service.rs" => Some(file.content),
            _ => None,
        })
        .expect("service.rs artifact")
}

#[test]
fn rust_jsonrpc_generates_valid_rust_for_stream_attrs_maps_forward_dcls_and_optional_fields() {
    let source = r#"
        interface DeviceApi;

        interface DeviceApi {
            @server_stream
            attribute string mode;

            map<string, long> stats(
                in string id,
                @optional in string tag,
                @optional out string note
            );

            @client_stream
            long upload(in string chunk);
        };
    "#;

    let code = generate_rust_jsonrpc(source);
    let parsed = syn::parse_file(&code).expect("generated rust_jsonrpc code must parse cleanly");

    let traits: Vec<&syn::ItemTrait> = parsed
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Trait(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(
        traits.len(),
        1,
        "forward declaration must not duplicate trait:\n{code}"
    );
    assert_eq!(traits[0].ident, "DeviceApi");

    let trait_methods: Vec<String> = traits[0]
        .items
        .iter()
        .filter_map(|item| match item {
            syn::TraitItem::Fn(func) => Some(func.sig.ident.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(
        trait_methods,
        vec![
            "get_attribute_mode",
            "set_attribute_mode",
            "watch_attribute_mode",
            "stats",
            "upload",
        ],
        "trait methods must be unique and ordered:\n{code}"
    );

    assert!(
        code.contains("::std::collections::BTreeMap<String, i32>"),
        "unbounded map must use fully qualified BTreeMap:\n{code}"
    );
    assert!(
        code.contains(
            "#[serde(default, skip_serializing_if = \"Option::is_none\")]\n    tag: Option<String>,"
        ),
        "@optional input param must carry serde default + skip_serializing_if:\n{code}"
    );
    assert!(
        code.contains(
            "#[serde(default, skip_serializing_if = \"Option::is_none\")]\n    pub note: Option<String>,"
        ),
        "@optional output param must carry serde default + skip_serializing_if:\n{code}"
    );

    // Server accepts_method must enumerate every unary method.
    let accepts_block = code
        .split("fn accepts_method")
        .nth(1)
        .and_then(|s| s.split("async fn validate_bidi").next())
        .expect("accepts_method block");
    for method in [
        "\"DeviceApi.get_attribute_mode\"",
        "\"DeviceApi.set_attribute_mode\"",
        "\"DeviceApi.stats\"",
    ] {
        assert!(
            accepts_block.contains(method),
            "accepts_method missing {method}:\n{accepts_block}"
        );
    }

    // Client builder must pass request_timeout into from_stream -> with_timeout.
    assert!(
        code.contains("pub fn with_request_timeout")
            && code.contains("ConcurrentClient::with_timeout(stream, timeout)"),
        "client builder must wire request_timeout to ConcurrentClient::with_timeout:\n{code}"
    );

    // Both client_stream trait and inherent methods must use Writer::open_json.
    assert_eq!(
        code.matches("Writer::open_json(io, \"DeviceApi.upload\")")
            .count(),
        2,
        "trait and inherent upload methods must both use Writer::open_json:\n{code}"
    );
    assert!(
        code.contains("stream.write_error(err).await?")
            && code.contains("outbound.write_error(err).await?"),
        "server stream handlers must propagate errors via write_error:\n{code}"
    );
}
