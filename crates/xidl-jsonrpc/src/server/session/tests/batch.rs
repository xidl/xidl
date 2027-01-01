use super::super::ServerSession;
use super::{SessionFixture, SessionHandler};
use crate::Error;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn spawn_batch_reports_missing_stream() {
    let (_client, server) = tokio::io::duplex(64);
    let mut session = SessionFixture::json(server, SessionHandler);
    session.writer = None;
    let items = vec![json!({"jsonrpc":"2.0","id":1,"method":"ok","params":null})];
    assert!(matches!(
        session.spawn_batch(items).await,
        Err(Error::Protocol("missing stream"))
    ));
}

#[tokio::test]
async fn run_writes_empty_batch_protocol_error() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client.write_all(b"[]\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let value: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    assert_eq!(value["id"], json!(null));
    assert_eq!(value["error"]["code"], json!(-32600));
    assert_eq!(value["error"]["message"], json!("empty batch"));
}

#[tokio::test]
async fn run_writes_batch_responses() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"[{"jsonrpc":"2.0","id":1,"method":"ok","params":{"a":2}}]"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let value: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    assert!(value.is_array());
    let items = value.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], json!(1));
    assert_eq!(items[0]["result"], json!({ "echo": { "a": 2 } }));
}

#[tokio::test]
async fn process_batch_empty_returns_no_responses() {
    let responses = ServerSession::<tokio::io::DuplexStream, SessionHandler>::process_batch(
        std::sync::Arc::new(SessionHandler),
        vec![],
        None,
    )
    .await;
    assert!(responses.is_empty());
}

#[tokio::test]
async fn batch_isolates_handler_panic_and_oversized_batch_response() {
    use tokio::io::{AsyncBufReadExt, BufReader};

    struct BatchHardeningHandler;

    #[async_trait::async_trait]
    impl crate::Handler for BatchHardeningHandler {
        async fn handle(
            &self,
            method: &str,
            params: serde_json::Value,
        ) -> Result<serde_json::Value, Error> {
            match method {
                "panic" => panic!("batch panic"),
                "big" => Ok(json!({ "blob": "x".repeat(512) })),
                _ => Ok(params),
            }
        }
    }

    let (client, server) = tokio::io::duplex(4096);
    let (client_read, mut client_write) = tokio::io::split(client);
    let mut reader = BufReader::new(client_read);
    let limits =
        super::super::SessionLimits::new(std::sync::Arc::new(tokio::sync::Semaphore::new(4)), 4);
    let config = super::super::SessionConfig::new(
        crate::codec::Codec::json().with_max_frame_len(320),
        limits,
    );
    let mut session = ServerSession::new(server, BatchHardeningHandler, config);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    let mut line = String::new();

    // 1. Batch with a panicking item and a normal item.
    client_write
        .write_all(
            br#"[{"jsonrpc":"2.0","id":1,"method":"panic","params":null},{"jsonrpc":"2.0","id":2,"method":"ok","params":"good"}]"#,
        )
        .await
        .unwrap();
    client_write.write_all(b"\n").await.unwrap();
    reader.read_line(&mut line).await.unwrap();
    let batch1_val: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
    let batch1 = batch1_val.as_array().unwrap();
    assert_eq!(batch1.len(), 2);
    assert_eq!(batch1[0]["id"], json!(1));
    assert_eq!(batch1[0]["error"]["code"], json!(-32603));
    assert_eq!(
        batch1[0]["error"]["message"],
        json!("internal server error")
    );
    assert_eq!(batch1[1]["id"], json!(2));
    assert_eq!(batch1[1]["result"], json!("good"));

    // 2. Oversized batch response falls back to compact per-item errors.
    line.clear();
    client_write
        .write_all(br#"[{"jsonrpc":"2.0","id":3,"method":"big","params":null}]"#)
        .await
        .unwrap();
    client_write.write_all(b"\n").await.unwrap();
    reader.read_line(&mut line).await.unwrap();
    let batch2_val: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
    let batch2 = batch2_val.as_array().unwrap();
    assert_eq!(batch2.len(), 1);
    assert_eq!(batch2[0]["id"], json!(3));
    assert_eq!(batch2[0]["error"]["code"], json!(-32603));
    assert!(
        batch2[0]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("response exceeds maximum frame length")
    );

    // 3. Oversized batch whose per-item fallback array also exceeds max_frame_len
    // collapses to a single compact id:null InternalError response.
    line.clear();
    client_write
        .write_all(
            br#"[{"jsonrpc":"2.0","id":10,"method":"big"},{"jsonrpc":"2.0","id":11,"method":"big"},{"jsonrpc":"2.0","id":12,"method":"big"},{"jsonrpc":"2.0","id":13,"method":"big"}]"#,
        )
        .await
        .unwrap();
    client_write.write_all(b"\n").await.unwrap();
    reader.read_line(&mut line).await.unwrap();
    let collapsed: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(collapsed["id"], serde_json::Value::Null);
    assert_eq!(collapsed["error"]["code"], json!(-32603));
    assert!(
        collapsed["error"]["message"]
            .as_str()
            .unwrap()
            .contains("response exceeds maximum frame length")
    );

    // 4. Subsequent request on the same session still succeeds cleanly.
    line.clear();
    client_write
        .write_all(br#"{"jsonrpc":"2.0","id":4,"method":"ok","params":"after"}"#)
        .await
        .unwrap();
    client_write.write_all(b"\n").await.unwrap();
    reader.read_line(&mut line).await.unwrap();
    let unary: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(unary["id"], json!(4));
    assert_eq!(unary["result"], json!("after"));

    client_write.shutdown().await.unwrap();
    task.await.unwrap();
}
