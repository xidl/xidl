use super::{TsHttpOutput, format_output};

fn output_with(source: &str) -> TsHttpOutput {
    TsHttpOutput {
        types: source.to_string(),
        zod: source.to_string(),
        client: source.to_string(),
        server: source.to_string(),
        errors: source.to_string(),
    }
}

#[test]
fn formats_every_rendered_typescript_artifact() {
    let output = format_output(output_with("const x={a:1};\n")).expect("format output");
    let expected = "const x = { a: 1 };\n";
    assert_eq!(output.types, expected);
    assert_eq!(output.zod, expected);
    assert_eq!(output.client, expected);
    assert_eq!(output.server, expected);
    assert_eq!(output.errors, expected);
}

#[test]
fn keeps_unparseable_artifacts_untouched() {
    let source = "const x =\n";
    let output = format_output(output_with(source)).expect("format output");
    assert_eq!(output.types, source);
    assert_eq!(output.zod, source);
    assert_eq!(output.client, source);
    assert_eq!(output.server, source);
    assert_eq!(output.errors, source);
}

#[test]
fn keeps_empty_artifacts_untouched() {
    let output = format_output(output_with(" \n\t")).expect("format output");
    assert_eq!(output.types, " \n\t");
}

#[test]
fn renders_unversioned_websocket_helpers_via_templates() {
    let typed = xidl_parser::parser::parser_text(
        r#"
        interface Chat {
            @bidi_stream
            @get(path = "/chat")
            string chat(in string text);
        };
        "#,
    )
    .expect("parse websocket idl");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower hir");
    let rest_hir = xidl_parser::rest_hir::project(&spec).expect("project rest hir");
    let mut renderer = super::TypescriptRestRenderer::new().expect("renderer");
    renderer.extend(&std::collections::HashMap::new());
    let output = super::render_spec(&spec, "chat", &renderer, &rest_hir).expect("render spec");
    let output = format_output(output).expect("format output");
    assert!(
        output
            .client
            .contains("export async function open_chatSession("),
        "client missing websocket helper:\n{}",
        output.client
    );
    assert!(
        output
            .client
            .contains("WsBidiSession<{ text: string }, string>"),
        "unversioned websocket helper should emit structured inline types:\n{}",
        output.client
    );
    assert!(
        output
            .server
            .contains("export function create_chatHandler("),
        "server missing websocket helper:\n{}",
        output.server
    );
    assert!(
        output
            .server
            .contains("WsBidiServerSession<{ text: string }, string>"),
        "server websocket helper should emit structured inline types:\n{}",
        output.server
    );
}

#[test]
fn renders_multipart_upload_client_server_and_schemas() {
    let typed = xidl_parser::parser::parser_text(
        r#"
        struct Meta { string author; };
        typedef sequence<octet, 16> SmallFile;
        typedef sequence<SmallFile, 4> FileBatch;
        interface Uploads {
            @post(path = "/v1/files")
            @request("multipart")
            string upload(
                string title,
                @rename("file") SmallFile content,
                FileBatch attachments,
                @optional Meta metadata
            );
        };
        "#,
    )
    .expect("parse multipart idl");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower hir");
    let rest_hir = xidl_parser::rest_hir::project(&spec).expect("project rest hir");
    let mut renderer = super::TypescriptRestRenderer::new().expect("renderer");
    renderer.extend(&std::collections::HashMap::new());
    let output = super::render_spec(&spec, "uploads", &renderer, &rest_hir).expect("render spec");
    let output = format_output(output).expect("format output");

    let dense_zod: String = output
        .zod
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let compact_server = output
        .server
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let compact_client = output
        .client
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    assert!(
        output.types.contains("content: Uint8Array;"),
        "types must use Uint8Array for typedef binary multipart part:\n{}",
        output.types
    );
    assert!(
        output.types.contains("attachments: Array<Uint8Array>;"),
        "types must use Array<Uint8Array> for typedef binary list multipart part:\n{}",
        output.types
    );
    assert!(
        dense_zod.contains("content:z.instanceof(Uint8Array).refine(")
            && dense_zod.contains("attachments:z.array(z.instanceof(Uint8Array).refine(")
            && output.zod.contains("value.byteLength <= 16")
            && output.zod.contains(".max(4)"),
        "zod must validate bounded Uint8Array and bounded binary list parts:\n{}",
        output.zod
    );
    assert!(
        output.client.contains("encodeMultipartBody")
            && compact_client.contains("wireName: 'file', key: 'content', partKind: 'binary'")
            && compact_client.contains(
                "wireName: 'metadata', key: 'metadata', partKind: 'json', optional: true"
            ),
        "client must import and call encodeMultipartBody with exact field metadata:\n{}",
        output.client
    );
    assert!(
        !output.client.contains("'Content-Type'") && !output.client.contains("\"Content-Type\""),
        "multipart client must let Fetch set boundary Content-Type header:\n{}",
        output.client
    );
    assert!(
        compact_server.contains("wireName: 'file', key: 'content', partKind: 'binary'")
            && compact_server
                .contains("wireName: 'attachments', key: 'attachments', partKind: 'binary_list'")
            && compact_server.contains(
                "wireName: 'metadata', key: 'metadata', partKind: 'json', optional: true"
            ),
        "server operation descriptor must declare paired multipart field metadata:\n{}",
        output.server
    );
}
