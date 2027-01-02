#![cfg(feature = "gen-go-jsonrpc")]

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use xidlc::driver::{File, Generator};

fn generate_files(
    target: &str,
    source: &str,
    props: HashMap<String, serde_json::Value>,
) -> Vec<File> {
    Generator::new(target.to_string())
        .generate_from_idl(source, Path::new("service.idl"), props)
        .expect("generate go-jsonrpc")
}

fn files_map(files: Vec<File>) -> BTreeMap<String, String> {
    files
        .into_iter()
        .map(|f| (f.path().to_string(), f.content().to_string()))
        .collect()
}

fn render_bundle(files: Vec<File>) -> String {
    let mut files = files;
    files.sort_by(|a, b| a.path().cmp(b.path()));
    let mut out = String::new();
    for file in files {
        out.push_str("===============\n");
        out.push_str(file.path());
        out.push_str("\n===============\n");
        out.push_str(file.content());
        if !file.content().ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

#[test]
fn go_jsonrpc_aliases_resolve_to_identical_artifacts() {
    let source = r#"
        module math {
            interface Calc {
                long add(in long a, in long b);
            };
        };
    "#;
    let canonical = render_bundle(generate_files("go-jsonrpc", source, HashMap::new()));
    for alias in ["go_jsonrpc", "golang-jsonrpc", "golang_jsonrpc"] {
        let rendered = render_bundle(generate_files(alias, source, HashMap::new()));
        assert_eq!(rendered, canonical, "alias {alias} diverged");
    }
}

#[test]
fn go_jsonrpc_generates_models_json_tags_oneway_exceptions_and_streams() {
    let source = r#"
        #pragma xidlc package telemetry

        typedef sequence<string> TagList;

        enum Mode {
            FAST,
            SAFE
        };

        union Outcome switch (long) {
            case 1: long count;
            case 2: string detail;
        };

        struct BaseRecord {
            string id;
        };

        struct MetricPoint : BaseRecord {
            @rename("metric_name") string name;
            Mode mode;
            Outcome outcome;
            TagList tags;
            @optional string note;
        };

        exception QuotaExceeded {
            string tenant;
            long limit;
        };

        interface Collector;

        interface Collector {
            @server_stream
            attribute string status;

            @oneway
            void record_event(in string category, @optional in string payload);

            MetricPoint ingest(
                in MetricPoint point,
                in map<string, long> labels,
                @optional out string receipt
            ) raises(QuotaExceeded);

            @server_stream
            MetricPoint watch_points(in string filter) raises(QuotaExceeded);

            @server_stream
            void watch_alerts(in string tenant, out string alert);

            @server_stream
            void watch_raw();

            @client_stream
            long upload_points(in MetricPoint point) raises(QuotaExceeded);

            @bidi_stream
            void sync_session(in MetricPoint inbound, out MetricPoint outbound);
        };
    "#;

    let map = files_map(generate_files(
        "go-jsonrpc",
        source,
        HashMap::from([("enable_metadata".to_string(), true.into())]),
    ));
    assert_eq!(map.len(), 2);
    let models = &map["telemetry.go"];
    let rpc = &map["telemetry_jsonrpc.go"];

    // Verify stdlib json tags and zero xidl-go-codec dependency on models.
    assert!(models.contains("package telemetry"));
    assert!(models.contains("\"encoding/json\""));
    assert!(!models.contains("xidl-go-codec"));
    assert!(!models.contains("xidl-go\""));
    assert!(models.contains("`json:\"metric_name\" xjson:\"metric_name\"`"));
    assert!(models.contains("`json:\"note,omitempty\" xjson:\"note,omitempty\"`"));
    assert!(models.contains("type QuotaExceeded struct"));
    assert!(models.contains("func (e *QuotaExceeded) Error() string"));

    // Verify JSON-RPC 2.0 standard error codes and wire types.
    for code in [
        "ErrCodeParseError ErrorCode = -32700",
        "ErrCodeInvalidRequest ErrorCode = -32600",
        "ErrCodeMethodNotFound ErrorCode = -32601",
        "ErrCodeInvalidParams ErrorCode = -32602",
        "ErrCodeInternalError ErrorCode = -32603",
        "ErrCodeServerError ErrorCode = -32000",
    ] {
        assert!(rpc.contains(code), "missing {code}");
    }

    // Forward declaration must not duplicate service or client types.
    assert_eq!(rpc.matches("type CollectorService interface").count(), 1);
    assert_eq!(rpc.matches("type CollectorClient struct").count(), 1);
    // WatchAttributeStatus must appear once on CollectorClient (no shadow duplicate).
    assert_eq!(
        rpc.matches("func (c *CollectorClient) WatchAttributeStatus(")
            .count(),
        1
    );

    // Oneway must use c.rpc.Notify, while unary uses c.rpc.Call.
    assert!(rpc.contains("c.rpc.Notify(ctx, \"Collector.record_event\", reqParams)"));
    assert!(rpc.contains("c.rpc.Call(ctx, \"Collector.ingest\", reqParams, &wire)"));

    // Custom exception codecs must be wired on methods with raises(QuotaExceeded).
    assert!(rpc.contains("encodeCollectorIngestError"));
    assert!(rpc.contains("decodeCollectorIngestRPCError"));
    assert!(rpc.contains("decodeIDLThrownException[QuotaExceeded]"));

    // Stream signatures and unused struct omission.
    assert!(rpc.contains("*ServerStreamReader[MetricPoint]"));
    assert!(rpc.contains("*ServerStreamReader[CollectorWatchAlertsResult]"));
    assert!(rpc.contains("*ServerStreamReader[json.RawMessage]"));
    assert!(rpc.contains("*ClientStreamWriter[CollectorUploadPointsParams, int32]"));
    assert!(rpc.contains("*BidiStream[CollectorSyncSessionResult, CollectorSyncSessionParams]"));
    assert!(!rpc.contains("type CollectorWatchPointsResult struct"));
    assert!(!rpc.contains("type CollectorWatchRawResult struct"));
    assert!(!rpc.contains("type CollectorRecordEventResult struct"));
}

#[test]
fn go_jsonrpc_escapes_keywords_and_handles_close_method_collision() {
    let source = r#"
        interface match {
            string type(in string func, in string ctx, in string string);
            void close();
            void rpc();
        };
    "#;
    let map = files_map(generate_files("go-jsonrpc", source, HashMap::new()));
    let rpc = &map["service_jsonrpc.go"];
    assert!(rpc.contains("type MatchService interface"));
    assert!(rpc.contains(
        "Type(ctx context.Context, func_ string, ctx_ string, string_ string) (string, error)"
    ));
    assert!(rpc.contains("Close(ctx context.Context) error"));
    assert!(rpc.contains("Rpc(ctx context.Context) error"));
    // Close() helper must be suppressed when an IDL method already uses Close.
    assert_eq!(rpc.matches("func (c *MatchClient) Close(").count(), 1);
}

#[test]
fn go_jsonrpc_bounded_strings_import_xidlgo_only_when_bounded() {
    let bounded = "struct Msg { string<16> text; }; interface Echo { string<8> ping(in Msg m); };";
    let map = files_map(generate_files("go-jsonrpc", bounded, HashMap::new()));
    assert!(map["service.go"].contains("\"github.com/xidl/xidl/golang/xidl-go\""));
    assert!(map["service_jsonrpc.go"].contains("\"github.com/xidl/xidl/golang/xidl-go\""));
    assert!(map["service_jsonrpc.go"].contains("xidlgo.BoundedString[xidlgo.D8]"));
}

#[test]
fn go_jsonrpc_snapshot_contract() {
    let source = r#"
        #pragma xidlc package calc

        module math {
            struct Pair {
                long a;
                @optional long b;
            };

            exception DivideByZero {
                string reason;
            };

            interface Calc {
                @oneway
                void notify_ready(in string node);

                long divide(in Pair pair, out long remainder) raises(DivideByZero);

                @server_stream
                long countdown(in long start);

                @client_stream
                long sum_all(in long value);

                @bidi_stream
                void echo_pairs(in Pair input, out long total);
            };
        };
    "#;
    let rendered = render_bundle(generate_files(
        "go-jsonrpc",
        source,
        HashMap::from([
            ("enable_metadata".to_string(), true.into()),
            ("enable_client".to_string(), true.into()),
            ("enable_server".to_string(), true.into()),
        ]),
    ));
    insta::assert_snapshot!("go_jsonrpc_calc_contract", rendered);
}

#[test]
fn go_jsonrpc_propagates_stream_attr_raises_and_bidi_single_return_framing() {
    let source = r#"
        exception WatchDenied {
            string reason;
        };

        interface StreamGuard {
            @server_stream
            readonly attribute string secret raises(WatchDenied);

            @bidi_stream
            string transform(in string token);
        };
    "#;
    let map = files_map(generate_files("go-jsonrpc", source, HashMap::new()));
    let rpc = &map["service_jsonrpc.go"];
    assert!(rpc.contains("encodeStreamGuardWatchAttributeSecretError"));
    assert!(rpc.contains("decodeStreamGuardWatchAttributeSecretRPCError"));
    assert!(rpc.contains("type StreamGuardTransformResult struct"));
    assert!(rpc.contains("decodeBidiSingleReturn[string](raw, \"return\")"));
}
