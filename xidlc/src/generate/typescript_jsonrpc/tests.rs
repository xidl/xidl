use std::collections::HashMap;
use std::path::Path;

use super::TypescriptJsonRpcGenerator;
use crate::jsonrpc::Artifact;

fn render_idl(source: &str, props: HashMap<String, serde_json::Value>) -> String {
    let typed = xidl_parser::parser::parser_text(source).expect("parse idl");
    let hir = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        Path::new("service.idl"),
    )
    .expect("lower hir");
    let doc = xidl_parser::jsonrpc_hir::project(&hir).expect("jsonrpc hir");
    let artifacts = TypescriptJsonRpcGenerator::generate(doc, Path::new("service.idl"), props)
        .expect("generate ts-jsonrpc");
    artifacts
        .into_iter()
        .find_map(|artifact| match artifact {
            Artifact::File(file) if file.path == "service.ts" => Some(file.content),
            _ => None,
        })
        .expect("service.ts artifact")
}

#[test]
fn rejects_disabled_client_and_server_roles() {
    let typed =
        xidl_parser::parser::parser_text("interface Ping { void ping(); };").expect("parse idl");
    let hir = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        Path::new("ping.idl"),
    )
    .expect("lower hir");
    let doc = xidl_parser::jsonrpc_hir::project(&hir).expect("jsonrpc hir");
    let err = TypescriptJsonRpcGenerator::generate(
        doc,
        Path::new("ping.idl"),
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(false)),
            ("enable_server".to_string(), serde_json::Value::Bool(false)),
        ]),
    )
    .expect_err("both client and server disabled must fail");
    assert!(
        err.to_string().contains("enable_client or enable_server"),
        "{err}"
    );
}

#[test]
fn client_and_server_flags_control_emitted_classes() {
    let source = "interface Echo { string ping(in string msg); };";
    let client_only = render_idl(
        source,
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(true)),
            ("enable_server".to_string(), serde_json::Value::Bool(false)),
        ]),
    );
    assert!(client_only.contains("export class EchoClient"));
    assert!(!client_only.contains("export class EchoServer"));

    let server_only = render_idl(
        source,
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(false)),
            ("enable_server".to_string(), serde_json::Value::Bool(true)),
        ]),
    );
    assert!(server_only.contains("export class EchoServer"));
    assert!(!server_only.contains("export class EchoClient"));
}

#[test]
fn renders_non_trailing_optional_params_and_shadowed_root_types() {
    let source = r#"
        struct RootConfig {
            string host;
        };

        module app {
            struct RootConfig {
                long port;
            };

            interface Worker {
                ::RootConfig apply(@optional in string tag, in long retries);
            };
        };
    "#;
    let output = render_idl(source, HashMap::new());
    assert!(
        output.contains("import type * as $xidl_root from './service'")
            || output.contains("import type * as $xidl_root from \"./service\""),
        "shadowed root reference should emit $xidl_root type import:\n{output}"
    );
    assert!(
        output.contains("$xidl_root.RootConfig"),
        "shadowed root return type should reference $xidl_root.RootConfig:\n{output}"
    );
    let compact: String = output.split_whitespace().collect();
    assert!(
        compact.contains("apply(tag:string|undefined,retries:number"),
        "non-trailing optional parameter must use `T | undefined`:\n{output}"
    );
}

#[test]
fn optional_single_outputs_and_nullable_any_params_preserve_cross_lang_wire_parity() {
    let source = r#"
        interface LookupApi {
            void try_find(in string key, @optional out string found);

            @client_stream
            void first_match(in string candidate, @optional out string matched);

            string accept_any(in any payload, @optional in string label);
        };
    "#;
    let output = render_idl(source, HashMap::new());
    let compact: String = output.split_whitespace().collect();

    // Unary & @client_stream single @optional out methods must pass `true` to
    // `$xidlUnwrapSingleField` so Go/Rust omitted `{}` results decode to `undefined`
    // rather than throwing -32600, and server handlers must omit undefined fields (`{}`).
    assert!(
        compact.contains("$xidlUnwrapSingleField<string|undefined>($wire,'found',true)")
            || compact.contains("$xidlUnwrapSingleField<string|undefined>($wire,\"found\",true)"),
        "unary single @optional out must allow omitted wire field:\n{output}"
    );
    assert!(
        compact
            .contains("$xidlUnwrapSingleField<string|undefined>($finalStep.value,'matched',true)")
            || compact.contains(
                "$xidlUnwrapSingleField<string|undefined>($finalStep.value,\"matched\",true)"
            ),
        "@client_stream single @optional out must allow omitted wire field:\n{output}"
    );
    assert!(
        compact.contains("return$result===undefined?{}:{['found']:$result}")
            || compact.contains("return$result===undefined?{}:{[\"found\"]:$result}"),
        "server unary single @optional out must emit `{{}}` when undefined:\n{output}"
    );

    // `any` parameters must be passed as `nullableFields` so explicit JSON `null`
    // is preserved for `any` while non-`any` required parameters reject `null` with -32602.
    assert!(
        compact.contains("$xidlAsParamsObject(_$params,['payload'],['payload'])")
            || compact.contains("$xidlAsParamsObject(_$params,[\"payload\"],[\"payload\"])"),
        "`any` parameter must be listed in nullableFields:\n{output}"
    );
}
