#![cfg(feature = "gen-typescript-jsonrpc")]

use std::collections::HashMap;
use std::path::Path;

fn generate_ts_jsonrpc(source: &str, props: HashMap<String, serde_json::Value>) -> String {
    let mut generator = xidlc::driver::Generator::new("typescript-jsonrpc".to_string());
    let files = generator
        .generate_from_idl(source, Path::new("service.idl"), props)
        .expect("generate typescript-jsonrpc");
    assert_eq!(files.len(), 1, "expected single service.ts output");
    assert_eq!(files[0].path(), "service.ts");
    let content = files[0].content().to_string();
    xidlc::fmt::format_typescript_source(&content)
        .expect("generated TypeScript JSON-RPC output must parse and format cleanly");
    content
}

fn snapshot_props() -> HashMap<String, serde_json::Value> {
    HashMap::from([
        ("enable_metadata".to_string(), false.into()),
        ("enable_client".to_string(), true.into()),
        ("enable_server".to_string(), true.into()),
    ])
}

fn extract_runtime_free_definitions(output: &str) -> &str {
    const MARKER: &str = "export function createInMemoryTransport(";
    if let Some(start) = output.find(MARKER) {
        let rest = &output[start..];
        if let Some(end) = rest.find("\n}\n") {
            return rest[end + 3..].trim();
        }
    }
    output
}

#[test]
fn typescript_jsonrpc_protocol_and_transport_surface_is_complete() {
    let output = generate_ts_jsonrpc("interface PingService { void ping(); };", snapshot_props());
    for symbol in [
        "export const JSONRPC_VERSION = '2.0' as const",
        "export interface JsonRpcRequest",
        "export type JsonRpcResponse",
        "export const JsonRpcErrorCode",
        "ParseError: -32700",
        "InvalidRequest: -32600",
        "MethodNotFound: -32601",
        "InvalidParams: -32602",
        "InternalError: -32603",
        "ServerError: -32000",
        "export class JsonRpcError",
        "export interface JsonRpcTransport",
        "export class HttpJsonRpcTransport",
        "export class NdjsonStreamTransport",
        "export class WebSocketJsonRpcTransport",
        "export class JsonRpcRouter",
        "export function createFetchTransport",
        "export function createNdjsonTransport",
        "export function createWebSocketTransport",
        "export function createInMemoryTransport",
    ] {
        assert!(
            output.contains(symbol),
            "generated TypeScript missing required symbol `{symbol}`"
        );
    }
}

#[test]
fn typescript_jsonrpc_unary_oneway_complex_types_and_custom_errors_snapshot() {
    let source = r#"
        module billing {
            enum PlanTier {
                FREE,
                PRO,
                ENTERPRISE
            };

            struct BaseEntity {
                string id;
            };

            struct Account : BaseEntity {
                string email;
                PlanTier tier;
                @optional string nickname;
                sequence<string> tags;
                map<string, long> quotas;
            };

            struct CancelledNotice {
                string reason;
            };

            @discriminator("kind")
            union PaymentEvent switch (long) {
                case 1:
                    Account upgraded;
                case 2:
                    CancelledNotice cancelled;
            };

            union MetricValue switch (long) {
                case 1:
                    long count;
                case 2:
                    string label;
            };

            typedef sequence<Account> AccountList;

            exception AccountNotFound {
                string account_id;
                @optional string reason;
            };

            interface BillingService;

            interface BillingService {
                Account get_account(
                    in string account_id,
                    @optional in boolean include_quotas
                ) raises(AccountNotFound);

                long apply_credit(
                    in string account_id,
                    inout long cents,
                    out string receipt_id
                ) raises(AccountNotFound);

                @oneway
                void record_event(in PaymentEvent event);

                AccountList list_accounts();
            };
        };
    "#;

    let output = generate_ts_jsonrpc(source, snapshot_props());
    let defs = extract_runtime_free_definitions(&output);

    let compact: String = defs.split_whitespace().collect();
    assert!(defs.contains("export namespace billing"));
    assert!(defs.contains("export type PlanTier = 'FREE' | 'PRO' | 'ENTERPRISE'"));
    assert!(defs.contains("export interface Account extends BaseEntity"));
    assert!(
        defs.contains("export class AccountNotFound extends JsonRpcError<AccountNotFoundData>")
    );
    assert!(
        compact.contains(
            "this.transport.notify('billing.BillingService.record_event',$params,$options)"
        ),
        "expected @oneway method to use transport.notify:\n{defs}"
    );
    assert!(defs.contains("AccountNotFound.decodeErrorObject"));

    insta::assert_snapshot!("ts_jsonrpc_unary_oneway_errors", defs);
}

#[test]
fn typescript_jsonrpc_streaming_attributes_and_reserved_words_snapshot() {
    let source = r#"
        struct SnapshotDto {
            string id;
        };

        interface StateApi {
            @server_stream
            attribute string mode;

            string match(
                in string type,
                in string params,
                in string options
            );

            @server_stream
            SnapshotDto watch_direct(in string filter);

            @server_stream
            void watch_snapshots(in string topic, out SnapshotDto snapshot);

            @client_stream
            long upload_chunks(in string chunk);

            @bidi_stream
            void chat(
                in string room_id,
                in string text,
                out string from,
                out string body
            );
        };
    "#;

    let output = generate_ts_jsonrpc(source, snapshot_props());
    let defs = extract_runtime_free_definitions(&output);

    for unary in [
        "'StateApi.get_attribute_mode'",
        "'StateApi.set_attribute_mode'",
        "'StateApi.match'",
    ] {
        assert!(
            defs.contains(unary),
            "expected unary method {unary} in generated server:\n{defs}"
        );
    }
    for stream in [
        "'StateApi.watch_attribute_mode'",
        "'StateApi.watch_direct'",
        "'StateApi.watch_snapshots'",
        "'StateApi.upload_chunks'",
        "'StateApi.chat'",
    ] {
        assert!(
            defs.contains(stream),
            "expected stream method {stream} in generated server:\n{defs}"
        );
    }
    assert!(defs.contains("_type: string, params: string, options: string"));
    assert!(defs.contains("AsyncIterable<SnapshotDto>"));
    assert!(defs.contains("AsyncIterable<StateApiWatchSnapshotsResult>"));
    assert!(defs.contains("AsyncIterable<StateApiUploadChunksParams>"));
    assert!(defs.contains("AsyncIterable<StateApiChatResult>"));

    insta::assert_snapshot!("ts_jsonrpc_streams_and_attributes", defs);
}

#[test]
fn typescript_jsonrpc_hardens_prototype_safety_abort_and_stream_attr_raises() {
    let source = r#"
        exception WatchDenied {
            string reason;
        };

        interface GuardedState {
            @server_stream
            readonly attribute string status raises(WatchDenied);

            string check(in string toString, @optional in string constructor);
        };
    "#;

    let output = generate_ts_jsonrpc(source, snapshot_props());
    assert!(output.contains("export function $xidlHasOwn("));
    assert!(output.contains("export function $xidlBindStreamAbort("));
    assert!(output.contains("export async function $xidlPumpServerStream<"));
    assert!(output.contains("Object.create(null)"));

    let defs = extract_runtime_free_definitions(&output);
    let compact: String = defs.split_whitespace().collect();
    assert!(
        compact.contains(
            "watch_attribute_status($options?:JsonRpcCallOptions):AsyncIterable<string>{const$transport=this.transport;const$raises:readonlyJsonRpcExceptionDeserializer[]=[WatchDenied.decodeErrorObject];"
        ),
        "expected @server_stream attribute watch method to propagate getter raises:\n{defs}"
    );
}
