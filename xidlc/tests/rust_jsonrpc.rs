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

fn find_struct<'a>(file: &'a syn::File, name: &str) -> &'a syn::ItemStruct {
    file.items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(s) if s.ident == name => Some(s),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing struct {name}"))
}

fn has_struct(file: &syn::File, name: &str) -> bool {
    file.items
        .iter()
        .any(|item| matches!(item, syn::Item::Struct(s) if s.ident == name))
}

fn find_trait<'a>(file: &'a syn::File, name: &str) -> &'a syn::ItemTrait {
    file.items
        .iter()
        .find_map(|item| match item {
            syn::Item::Trait(t) if t.ident == name => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing trait {name}"))
}

fn find_impl_fn<'a>(
    file: &'a syn::File,
    trait_ident: Option<&str>,
    fn_name: &str,
) -> Option<&'a syn::ImplItemFn> {
    file.items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Impl(imp) => {
                let trait_matches = match (trait_ident, &imp.trait_) {
                    (Some(expected), Some((path, _))) => path
                        .segments
                        .last()
                        .is_some_and(|seg| seg.ident == expected),
                    (None, None) => true,
                    _ => false,
                };
                trait_matches.then_some(imp)
            }
            _ => None,
        })
        .flat_map(|imp| imp.items.iter())
        .find_map(|item| match item {
            syn::ImplItem::Fn(func) if func.sig.ident == fn_name => Some(func),
            _ => None,
        })
}

fn pretty_item(item: syn::Item) -> String {
    let mut file = syn::parse_file("").expect("empty syn file");
    file.items.push(item);
    prettyplease::unparse(&file)
}

fn pretty_impl_fn(func: &syn::ImplItemFn) -> String {
    let mut imp: syn::ItemImpl = syn::parse_str("impl Dummy {}").expect("dummy impl");
    imp.items.push(syn::ImplItem::Fn(func.clone()));
    pretty_item(syn::Item::Impl(imp))
}

fn pretty_trait_fn(func: &syn::TraitItemFn) -> String {
    let mut tr: syn::ItemTrait = syn::parse_str("trait Dummy {}").expect("dummy trait");
    tr.items.push(syn::TraitItem::Fn(func.clone()));
    pretty_item(syn::Item::Trait(tr))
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

    // Inspect optional params/outputs and BTreeMap field types via AST.
    let stats_params_src = pretty_item(syn::Item::Struct(
        find_struct(&parsed, "DeviceApiStatsParams").clone(),
    ));
    assert!(
        stats_params_src.contains("default")
            && stats_params_src.contains("Option::is_none")
            && stats_params_src.contains("tag: Option<String>"),
        "@optional input param must carry serde default + skip_serializing_if:\n{stats_params_src}"
    );
    let stats_result_src = pretty_item(syn::Item::Struct(
        find_struct(&parsed, "DeviceApiStatsResult").clone(),
    ));
    assert!(
        stats_result_src.contains("::std::collections::BTreeMap<String, i32>")
            && stats_result_src.contains("default")
            && stats_result_src.contains("Option::is_none")
            && stats_result_src.contains("pub note: Option<String>"),
        "@optional output + unbounded map must be present on stats result:\n{stats_result_src}"
    );

    // Handler::accepts_method must include ONLY unary methods; accepts_bidi must include streams.
    let accepts_method_src = pretty_impl_fn(
        find_impl_fn(&parsed, Some("Handler"), "accepts_method").expect("Handler::accepts_method"),
    );
    for unary in [
        "\"DeviceApi.get_attribute_mode\"",
        "\"DeviceApi.set_attribute_mode\"",
        "\"DeviceApi.stats\"",
    ] {
        assert!(
            accepts_method_src.contains(unary),
            "accepts_method missing {unary}:\n{accepts_method_src}"
        );
    }
    for stream in ["\"DeviceApi.watch_attribute_mode\"", "\"DeviceApi.upload\""] {
        assert!(
            !accepts_method_src.contains(stream),
            "accepts_method must exclude stream method {stream}:\n{accepts_method_src}"
        );
    }
    let accepts_bidi_src = pretty_impl_fn(
        find_impl_fn(&parsed, Some("Handler"), "accepts_bidi").expect("Handler::accepts_bidi"),
    );
    for stream in ["\"DeviceApi.watch_attribute_mode\"", "\"DeviceApi.upload\""] {
        assert!(
            accepts_bidi_src.contains(stream),
            "accepts_bidi missing {stream}:\n{accepts_bidi_src}"
        );
    }

    // Client builder must expose framing/timeout methods and wire ConcurrentClient::builder.
    for builder_fn in [
        "with_request_timeout",
        "with_max_frame_len",
        "with_write_timeout",
        "with_handshake_timeout",
    ] {
        assert!(
            find_impl_fn(&parsed, None, builder_fn).is_some(),
            "missing DeviceApiClientBuilder::{builder_fn}"
        );
    }
    let from_stream_src =
        pretty_impl_fn(find_impl_fn(&parsed, None, "from_stream").expect("from_stream"));
    assert!(
        from_stream_src.contains("ConcurrentClient::builder")
            && from_stream_src.contains("with_max_frame_len")
            && from_stream_src.contains("with_timeout"),
        "from_stream must configure ConcurrentClient::builder:\n{from_stream_src}"
    );

    // Client must implement Clone for all S, expose lifecycle helpers, and not shadow get_attribute_mode.
    assert!(
        find_impl_fn(&parsed, Some("Clone"), "clone").is_some()
            && find_impl_fn(&parsed, None, "close").is_some()
            && find_impl_fn(&parsed, None, "is_closed").is_some()
            && find_impl_fn(&parsed, None, "raw_client").is_some()
            && find_impl_fn(&parsed, None, "watch_attribute_mode").is_some(),
        "client must expose Clone, lifecycle helpers, and inherent watch_attribute_mode"
    );
    assert!(
        find_impl_fn(&parsed, None, "get_attribute_mode").is_none(),
        "inherent watch helper must not shadow get_attribute_mode"
    );

    // Both trait and inherent client_stream methods must open streams via stream_options.
    let trait_upload_src = pretty_impl_fn(
        find_impl_fn(&parsed, Some("DeviceApi"), "upload").expect("trait upload impl"),
    );
    let inherent_upload_src =
        pretty_impl_fn(find_impl_fn(&parsed, None, "upload").expect("inherent upload"));
    assert!(trait_upload_src.contains("open_client_stream"));
    assert!(inherent_upload_src.contains("open_client_stream"));

    // Server handle_bidi must drive server streams via write_stream and propagate errors.
    let handle_bidi_src = pretty_impl_fn(
        find_impl_fn(&parsed, Some("Handler"), "handle_bidi").expect("Handler::handle_bidi"),
    );
    assert!(
        handle_bidi_src.contains("write_stream") && handle_bidi_src.contains("write_error"),
        "handle_bidi must use write_stream and write_error:\n{handle_bidi_src}"
    );
}

#[test]
fn rust_jsonrpc_uses_pascal_case_typed_server_streams_and_omits_unused_result_structs() {
    let source = r#"
        struct SnapshotDto {
            string id;
        };

        interface StateApi {
            SnapshotDto health();

            string match(in string type);

            @server_stream
            SnapshotDto watch_direct(in string filter);

            @server_stream
            void watch_snapshots(out SnapshotDto snapshot);

            @server_stream
            void watch_raw(in string topic);

            @bidi_stream
            void chat(in string input, out string reply);
        };

        interface match {
            string type();
        };
    "#;

    let code = generate_rust_jsonrpc(source);
    let parsed = syn::parse_file(&code).expect("generated rust_jsonrpc code must parse cleanly");

    // Wrapper structs must use PascalCase and strip r# from both interface and method names.
    for expected in [
        "StateApiHealthParams",
        "StateApiHealthResult",
        "StateApiMatchParams",
        "StateApiMatchResult",
        "StateApiWatchDirectParams",
        "StateApiWatchSnapshotsParams",
        "StateApiWatchSnapshotsResult",
        "StateApiWatchRawParams",
        "MatchTypeParams",
        "MatchTypeResult",
    ] {
        assert!(has_struct(&parsed, expected), "missing struct {expected}");
    }

    // Keyword parameter/method escaping must preserve wire names.
    let match_params_src = pretty_item(syn::Item::Struct(
        find_struct(&parsed, "StateApiMatchParams").clone(),
    ));
    assert!(
        match_params_src.contains("#[serde(rename = \"type\")]")
            && match_params_src.contains("r#type: String"),
        "keyword param must escape Rust ident and preserve wire name:\n{match_params_src}"
    );

    // Unused result structs must NOT be emitted (no dead_code warnings).
    for forbidden in [
        "StateApiWatchDirectResult",
        "StateApiWatchRawResult",
        "StateApiChatResult",
        "StateApihealthParams",
        "StateApiwatchSnapshotsResult",
    ] {
        assert!(
            !has_struct(&parsed, forbidden),
            "must not emit struct {forbidden}"
        );
    }

    // Verify per-method typed @server_stream signatures on trait and inherent client helpers.
    let state_trait = find_trait(&parsed, "StateApi");
    let trait_fn_src = |name: &str| {
        state_trait
            .items
            .iter()
            .find_map(|item| match item {
                syn::TraitItem::Fn(func) if func.sig.ident == name => Some(pretty_trait_fn(func)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing StateApi::{name}"))
    };
    assert!(trait_fn_src("watch_direct").contains("BoxStream<'a, SnapshotDto>"));
    assert!(
        trait_fn_src("watch_snapshots").contains("BoxStream<'a, StateApiWatchSnapshotsResult>")
    );
    assert!(trait_fn_src("watch_raw").contains("BoxStream<'a, serde_json::Value>"));

    let inherent_watch_direct =
        pretty_impl_fn(find_impl_fn(&parsed, None, "watch_direct").expect("inherent watch_direct"));
    assert!(inherent_watch_direct.contains("Reader<'static, SnapshotDto>"));
    let inherent_watch_snapshots = pretty_impl_fn(
        find_impl_fn(&parsed, None, "watch_snapshots").expect("inherent watch_snapshots"),
    );
    assert!(inherent_watch_snapshots.contains("Reader<'static, StateApiWatchSnapshotsResult>"));
    let inherent_watch_raw =
        pretty_impl_fn(find_impl_fn(&parsed, None, "watch_raw").expect("inherent watch_raw"));
    assert!(inherent_watch_raw.contains("Reader<'static, serde_json::Value>"));
}
