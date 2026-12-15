use super::parse;
use crate::rest_hir::project;

#[test]
fn maps_declared_statuses_and_preserves_default_statuses() {
    let spec = parse(
        r#"
        @http(value="409") exception Conflict { string detail; };
        @http union Payload switch (ContentType) { case ContentType::Json: string value; };
        interface Api {
            @post @http(201) Payload create() raises(Conflict);
            @post @http(status = 202) void enqueue();
            @post @http(204) void save(@header out string token);
            @post @http(205) void reset(@cookie out string session);
            @post @http(299) string custom();
            @head void probe();
            @post void clear();
            @get string read();
        };
    "#,
    );
    let doc = project(&spec).unwrap();
    let ops = &doc.interfaces[0].operations;
    assert_eq!(
        ops.iter()
            .map(|op| op.http.response.status.as_str())
            .collect::<Vec<_>>(),
        ["201", "202", "204", "205", "299", "200", "204", "200"]
    );
    assert_eq!(ops[0].http.response.representations.len(), 1);
    assert_eq!(ops[2].http.response.header.len(), 1);
    assert_eq!(ops[3].http.response.cookie.len(), 1);
}

#[test]
fn rejects_invalid_statuses_and_incompatible_responses() {
    for (operation, reason) in [
        ("@http(199) void run();", "200..=299"),
        ("@http(300) void run();", "200..=299"),
        ("@http(400) void run();", "200..=299"),
        ("@http void run();", "integer status"),
        (r#"@http("201") void run();"#, "integer status"),
        ("@http(201.5) void run();", "integer status"),
        ("@http(200) @http(201) void run();", "duplicate @http"),
        (
            r#"@upgrade(protocol="websocket") @http(200) void run(in string msg, out string reply);"#,
            "upgrade handshake",
        ),
        (
            "@bidi_stream @http(201) void run(in string msg, out string reply);",
            "upgrade handshake",
        ),
        ("@head @http(201) void run();", "HEAD requires HTTP 200"),
        ("@http(204) string run();", "204 cannot carry"),
        ("@server_stream @http(205) void run();", "205 cannot carry"),
        (
            "@http(205) void run(out string payload);",
            "205 cannot carry",
        ),
        (
            "@get @server_stream @http(204) string run();",
            "204 cannot carry",
        ),
    ] {
        let spec = parse(&format!("interface Api {{ {operation} }};"));
        let error = project(&spec).unwrap_err().to_string();
        assert!(error.contains(reason), "{operation}: {error}");
    }
}
