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

#[test]
fn renders_numeric_bounds_in_rest_request_response_and_exception_schemas() {
    let typed = xidl_parser::parser::parser_text(
        r#"
        const uint32 MAX_PAGE = 100;
        typedef uint32 Count;
        struct BudgetConfig {
            @range(min = 0, max = 100000) uint32 daily_budget;
            @min(5) @max(500) int32 limit;
            @range(min = 0.0, max = 1.0) double ratio;
        };
        @http(429)
        exception RateLimited {
            @header("Retry-After") @range(min = 1, max = 3600) uint32 retry_after;
            @cookie("x_bucket") @max(10) uint8 bucket;
            @min(100) Count code;
        };
        interface Items {
            @get(path = "/items/{id}")
            BudgetConfig list(
                @path @min(1) uint32 id,
                @query @range(min = 1, max = MAX_PAGE) uint32 page_size,
                @query @min(-10) @max(10) int32 offset,
                @query @range(min = 0.0, max = 1.0) double ratio,
                @header @max(50) Count header_limit,
                @cookie @optional @max(5) uint8 tier
            ) raises (RateLimited);

            @post(path = "/items")
            void update(
                @range(min = 1, max = 500) Count count,
                @range(min = 0.0, max = 1.0) double weight,
                @range(min = 1, max = 10) out uint32 applied
            );
        };
        "#,
    )
    .expect("parse numeric bounds rest idl");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower hir");
    let rest_hir = xidl_parser::rest_hir::project(&spec).expect("project rest hir");
    let mut renderer = super::TypescriptRestRenderer::new().expect("renderer");
    renderer.extend(&std::collections::HashMap::new());
    let output = super::render_spec(&spec, "range_rest", &renderer, &rest_hir).expect("render");
    let output = format_output(output).expect("format");

    let dense_zod: String = output
        .zod
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let dense_client: String = output
        .client
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let dense_server: String = output
        .server
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();

    assert!(
        dense_zod.contains(
            "id:z.union([z.number(),z.string().regex(/^[+]?[0-9]+(?![\\s\\S])/).transform(Number)]).pipe(z.number().min(1).max(4294967295).refine(Number.isInteger,'expectedaninteger'))"
        ),
        "@path @min(1) uint32 must retain primitive upper bound:\n{}",
        output.zod
    );
    assert!(
        dense_zod.contains(
            "page_size:z.union([z.number(),z.string().regex(/^[+]?[0-9]+(?![\\s\\S])/).transform(Number)]).pipe(z.number().min(1).max(100).refine(Number.isInteger,'expectedaninteger'))"
        ),
        "@query @range with constant must narrow bounds:\n{}",
        output.zod
    );
    assert!(
        dense_zod.contains(
            "offset:z.union([z.number(),z.string().regex(/^[+-]?[0-9]+(?![\\s\\S])/).transform(Number)]).pipe(z.number().min(-10).max(10).refine(Number.isInteger,'expectedaninteger'))"
        ),
        "signed @query integer must accept signed regex and declared bounds:\n{}",
        output.zod
    );
    assert!(
        dense_zod.contains(
            "ratio:z.union([z.number(),z.string().regex(/^[+-]?(?:[0-9]+(?:\\.[0-9]*)?|\\.[0-9]+)(?:[eE][+-]?[0-9]+)?(?![\\s\\S])/).transform(Number)]).pipe(z.number().min(0).max(1))"
        ),
        "@query double @range must emit float regex and bounds:\n{}",
        output.zod
    );
    assert!(
        dense_zod.contains(
            "header_limit:z.union([z.number(),z.string().regex(/^[+]?[0-9]+(?![\\s\\S])/).transform(Number)]).pipe(z.number().min(0).max(50).refine(Number.isInteger,'expectedaninteger'))"
        ),
        "@header typedef @max must expand and keep uint32 lower bound:\n{}",
        output.zod
    );
    assert!(
        dense_zod.contains(
            "tier:z.union([z.number(),z.string().regex(/^[+]?[0-9]+(?![\\s\\S])/).transform(Number)]).pipe(z.number().min(0).max(5).refine(Number.isInteger,'expectedaninteger')).optional()"
        ),
        "@cookie @optional @max uint8 must apply bounds before optional:\n{}",
        output.zod
    );
    assert!(
        dense_zod.contains("count:models.CountSchema.min(1).max(500)")
            && dense_zod.contains("weight:z.number().min(0).max(1)")
            && dense_zod.contains(
                "applied:z.number().min(1).max(10).refine(Number.isInteger,'expectedaninteger')"
            ),
        "strict body and out response params must enforce numeric bounds:\n{}",
        output.zod
    );
    assert!(
        dense_client.contains("code:ifaceSchemas.models.CountSchema.min(100)")
            && dense_client.contains(
                "z.number().min(1).max(3600).refine(Number.isInteger,'expectedaninteger').parse(error.retry_after)"
            )
            && dense_client.contains(
                "z.number().min(0).max(10).refine(Number.isInteger,'expectedaninteger').parse(error.bucket)"
            ),
        "client exception parsing must enforce body, header, and cookie bounds:\n{}",
        output.client
    );
    assert!(
        dense_server.contains("code:ifaceSchemas.models.CountSchema.min(100)")
            && dense_server.contains(
                "retry_after:z.number().min(1).max(3600).refine(Number.isInteger,'expectedaninteger')"
            )
            && dense_server.contains(
                "bucket:z.number().min(0).max(10).refine(Number.isInteger,'expectedaninteger')"
            ),
        "server exception validation must enforce body, header, and cookie bounds:\n{}",
        output.server
    );
}
