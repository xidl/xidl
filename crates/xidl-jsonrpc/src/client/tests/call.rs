use super::super::Client;
use crate::Error;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

#[tokio::test]
async fn call_sends_request_and_parses_result() {
    let (client_side, server_side) = duplex(512);
    let (mut server_read, mut server_write) = tokio::io::split(server_side);

    let server = tokio::spawn(async move {
        let mut request = Vec::new();
        let mut buf = [0_u8; 256];
        loop {
            let n = server_read.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            if request.ends_with(b"\n") {
                break;
            }
        }

        assert_eq!(
            String::from_utf8(request).unwrap(),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"sum\",\"params\":{\"a\":1}}\n"
        );

        server_write
            .write_all(br#"{"jsonrpc":"2.0","id":1,"result":{"total":2}}"#)
            .await
            .unwrap();
        server_write.write_all(b"\n").await.unwrap();
    });

    let mut client = Client::new(client_side);
    let value: serde_json::Value = client.call("sum", json!({"a": 1})).await.unwrap();
    assert_eq!(value, json!({"total": 2}));
    server.await.unwrap();
}

#[tokio::test]
async fn call_handles_protocol_and_server_errors() {
    let (client_side, server_side) = duplex(512);
    let (mut server_read, mut server_write) = tokio::io::split(server_side);

    let server = tokio::spawn(async move {
        let mut discard = Vec::new();
        let mut buf = [0_u8; 256];
        loop {
            let n = server_read.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            discard.extend_from_slice(&buf[..n]);
            if discard.ends_with(b"\n") {
                break;
            }
        }

        server_write
            .write_all(br#"{"jsonrpc":"2.0","id":2,"result":null}"#)
            .await
            .unwrap();
        server_write.write_all(b"\n").await.unwrap();
    });

    let mut client = Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("sum", json!({})).await,
        Err(Error::Protocol("unexpected JSON-RPC id"))
    ));
    server.await.unwrap();

    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(br#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"boom","data":{"retry":false}}}"#)
            .await
            .unwrap();
        server_write.write_all(b"\n").await.unwrap();
    });

    let mut client = Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("sum", json!({})).await,
        Err(Error::Rpc { message, .. }) if message == "boom"
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn call_errors_when_response_is_missing() {
    let (client_side, server_side) = duplex(64);
    let server = tokio::spawn(async move {
        let mut server_side = server_side;
        let mut request = Vec::new();
        let mut buf = [0_u8; 64];
        loop {
            let n = server_side.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            if request.ends_with(b"\n") {
                break;
            }
        }
    });
    let mut client = Client::new(client_side);

    let err = client
        .call::<_, serde_json::Value>("sum", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Protocol("no response")));
    server.await.unwrap();
}

#[tokio::test]
async fn call_preserves_custom_server_error_codes() {
    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(
                br#"{"jsonrpc":"2.0","id":1,"error":{"code":-32001,"message":"custom boom"}}"#,
            )
            .await
            .unwrap();
        server_write.write_all(b"\n").await.unwrap();
    });

    let mut client = Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("sum", json!({})).await,
        Err(Error::Rpc {
            code: crate::ErrorCode::Custom(-32001),
            message,
            ..
        }) if message == "custom boom"
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn call_skips_notifications_and_accepts_null_result() {
    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(
                br#"{"jsonrpc":"2.0","method":"notice","params":{"ready":true}}
{"jsonrpc":"2.0","id":1,"result":null}
"#,
            )
            .await
            .unwrap();
    });

    let mut client = Client::new(client_side);
    let result: serde_json::Value = client.call("sum", json!({})).await.unwrap();
    assert_eq!(result, serde_json::Value::Null);
    server.await.unwrap();
}

#[tokio::test]
async fn call_rejects_invalid_response_version() {
    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(
                br#"{"id":1,"result":true}
"#,
            )
            .await
            .unwrap();
    });

    let mut client = Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("sum", json!({})).await,
        Err(Error::Protocol("invalid JSON-RPC response version"))
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn call_rejects_response_with_result_and_error() {
    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(
                br#"{"jsonrpc":"2.0","id":1,"result":true,"error":{"code":-32000,"message":"boom"}}
"#,
            )
            .await
            .unwrap();
    });

    let mut client = Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("sum", json!({})).await,
        Err(Error::Protocol(
            "JSON-RPC response must contain exactly one result or error"
        ))
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn call_surfaces_null_id_error_and_rejects_explicit_null_error_field() {
    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(
                br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse failed"}}
"#,
            )
            .await
            .unwrap();
    });
    let mut client = Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("sum", json!({})).await,
        Err(Error::Rpc {
            code: crate::ErrorCode::ParseError,
            message,
            ..
        }) if message == "parse failed"
    ));
    server.await.unwrap();

    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":1,\"error\":null}\n")
            .await
            .unwrap();
    });
    let mut client = Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("sum", json!({})).await,
        Err(Error::Json(_))
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn client_notify_writes_notification_frame() {
    let (client_side, mut server_side) = duplex(512);
    let server = tokio::spawn(async move {
        let mut buf = String::new();
        server_side.read_to_string(&mut buf).await.unwrap();
        let value: serde_json::Value = serde_json::from_str(buf.trim()).unwrap();
        assert_eq!(value["jsonrpc"], "2.0");
        assert!(value.get("id").is_none());
        assert_eq!(value["method"], "ping");
        assert_eq!(value["params"], json!({"ok": true}));
    });
    let mut client = Client::new(client_side);
    client.notify("ping", json!({"ok": true})).await.unwrap();
    drop(client);
    server.await.unwrap();
}

#[tokio::test]
async fn client_with_max_frame_len_enforces_custom_limit() {
    let (client_side, _server_side) = duplex(512);
    let mut client = Client::new(client_side).with_max_frame_len(64);
    let err = client
        .call::<_, serde_json::Value>("echo", json!("x".repeat(80)))
        .await
        .expect_err("outbound request exceeding custom limit must fail");
    assert!(matches!(
        err,
        Error::FrameTooLarge {
            max: 64,
            framing: "json"
        }
    ));

    let (client_side, server_side) = duplex(512);
    let (mut server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        let mut buf = [0_u8; 256];
        let _ = server_read.read(&mut buf).await.unwrap();
        let oversized = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\"{}\"}}\n",
            "y".repeat(80)
        );
        server_write.write_all(oversized.as_bytes()).await.unwrap();
    });
    let mut client = Client::new(client_side).with_max_frame_len(64);
    let err = client
        .call::<_, serde_json::Value>("echo", json!("ok"))
        .await
        .expect_err("inbound response exceeding custom limit must fail");
    assert!(matches!(
        err,
        Error::FrameTooLarge {
            max: 64,
            framing: "json"
        }
    ));
    server.await.unwrap();
}
