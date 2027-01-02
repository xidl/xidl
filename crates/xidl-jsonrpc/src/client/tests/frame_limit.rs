use crate::{ConcurrentClient, Error};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex};

#[tokio::test]
async fn concurrent_client_with_max_frame_len_enforces_custom_limit() {
    let (client_side, _server_side) = duplex(512);
    let client = ConcurrentClient::with_max_frame_len(client_side, 64);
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

    let (client_side, server_side) = duplex(1024);
    let (server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        let mut line = Vec::new();
        let mut server_read = BufReader::new(server_read);
        server_read.read_until(b'\n', &mut line).await.unwrap();
        let oversized = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\"{}\"}}\n",
            "z".repeat(120)
        );
        server_write.write_all(oversized.as_bytes()).await.unwrap();
    });
    let client = ConcurrentClient::builder(client_side)
        .with_timeout(std::time::Duration::from_secs(2))
        .with_max_frame_len(64)
        .build();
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

#[tokio::test]
async fn clients_reject_missing_or_invalid_response_ids_and_unversioned_notifications() {
    // 1. Client rejects response missing required `"id"` member.
    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(b"{\"jsonrpc\":\"2.0\",\"error\":{\"code\":-32700,\"message\":\"oops\"}}\n")
            .await
            .unwrap();
    });
    let mut client = crate::Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("echo", json!({})).await,
        Err(Error::Protocol("missing JSON-RPC response id"))
    ));
    server.await.unwrap();

    // 2. Client rejects unversioned pseudo-notification instead of silently skipping it.
    let (client_side, server_side) = duplex(512);
    let (_server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        server_write
            .write_all(b"{\"method\":\"unversioned_notice\"}\n")
            .await
            .unwrap();
    });
    let mut client = crate::Client::new(client_side);
    assert!(matches!(
        client.call::<_, serde_json::Value>("echo", json!({})).await,
        Err(Error::Protocol("invalid JSON-RPC response version"))
    ));
    server.await.unwrap();

    // 3. ConcurrentClient fails sole pending call immediately on missing/invalid response id.
    let (client_side, server_side) = duplex(512);
    let (server_read, mut server_write) = tokio::io::split(server_side);
    let server = tokio::spawn(async move {
        let mut line = Vec::new();
        let mut server_read = BufReader::new(server_read);
        server_read.read_until(b'\n', &mut line).await.unwrap();
        server_write
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":{\"bad\":1},\"result\":1}\n")
            .await
            .unwrap();
    });
    let concurrent = ConcurrentClient::with_timeout(client_side, std::time::Duration::from_secs(2));
    assert!(matches!(
        concurrent
            .call::<_, serde_json::Value>("echo", json!({}))
            .await,
        Err(Error::Protocol("invalid JSON-RPC response id"))
    ));
    server.await.unwrap();
}
