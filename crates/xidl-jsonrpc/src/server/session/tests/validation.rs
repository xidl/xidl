use super::{MAX_FRAME_LEN, SessionFixture, SessionHandler};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn run_rejects_invalid_id_types_with_null_id() {
    let (mut client, server) = tokio::io::duplex(1024);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"{"jsonrpc":"2.0","id":{"bad":1},"method":"ok","params":null}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client
        .write_all(br#"{"jsonrpc":"1.0","id":[1,2],"method":"ok","params":null}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let responses = output
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["id"], Value::Null);
    assert_eq!(responses[0]["error"]["code"], json!(-32600));
    assert_eq!(
        responses[0]["error"]["message"],
        json!("invalid request id")
    );
    assert_eq!(responses[1]["id"], Value::Null);
    assert_eq!(responses[1]["error"]["code"], json!(-32600));
}

#[tokio::test]
async fn run_rejects_batches_exceeding_max_batch_size() {
    let (mut client, server) = tokio::io::duplex(1024);
    let limits =
        super::super::SessionLimits::new(std::sync::Arc::new(tokio::sync::Semaphore::new(4)), 4)
            .with_max_batch_size(2);
    let mut session = super::super::ServerSession::new(
        server,
        SessionHandler,
        super::super::SessionConfig::new(crate::codec::Codec::json(), limits),
    );
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(
            br#"[{"jsonrpc":"2.0","id":1,"method":"ok"},{"jsonrpc":"2.0","id":2,"method":"ok"},{"jsonrpc":"2.0","id":3,"method":"ok"}]"#,
        )
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let value: Value = serde_json::from_str(output.trim()).unwrap();
    assert_eq!(value["id"], Value::Null);
    assert_eq!(value["error"]["code"], json!(-32600));
    assert_eq!(
        value["error"]["message"],
        json!("batch exceeds maximum size")
    );
}

#[tokio::test]
async fn run_closes_connection_when_oversized_frame_exceeds_drain_budget() {
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (mut client_read, mut client_write) = tokio::io::split(client);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    let writer = tokio::spawn(async move {
        let chunk = vec![b' '; 16 * 1024];
        let mut remaining = MAX_FRAME_LEN * 2 + 4096;
        let mut saw_write_err = false;
        while remaining > 0 {
            let n = remaining.min(chunk.len());
            if client_write.write_all(&chunk[..n]).await.is_err() {
                saw_write_err = true;
                break;
            }
            remaining -= n;
        }
        if !saw_write_err {
            // Terminate the oversized line and send a valid next-line request;
            // if the server stayed open instead of closing, id=99 would execute.
            let _ = client_write
                .write_all(
                    b"\n{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"ok\",\"params\":\"after\"}\n",
                )
                .await;
        }
        // Keep client_write alive until server exits so server exit proves server-side close.
        client_write
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), task)
        .await
        .expect("server must close session without waiting for client EOF")
        .unwrap();
    let client_write = writer.await.unwrap();
    let mut output = String::new();
    client_read.read_to_string(&mut output).await.unwrap();
    drop(client_write);
    let responses = output
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["id"], Value::Null);
    assert_eq!(responses[0]["error"]["code"], json!(-32700));
    assert!(
        responses[0]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("frame exceeds maximum length")
    );
}
