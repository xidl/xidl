use super::super::response::ResponseCodec;
use super::{ErrorReader, MAX_FRAME_LEN, SessionFixture, SessionHandler};
use crate::Error;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn run_handles_success_and_error_responses() {
    let (mut client, server) = tokio::io::duplex(1024);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"{"jsonrpc":"2.0","id":1,"method":"ok","params":{"a":1}}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client
        .write_all(br#"{"jsonrpc":"2.0","id":2,"method":"rpc","params":null}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let responses = output
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 2);
    let first = responses
        .iter()
        .find(|response| response["id"] == json!(1))
        .expect("id 1 response");
    let second = responses
        .iter()
        .find(|response| response["id"] == json!(2))
        .expect("id 2 response");
    assert_eq!(first["result"], json!({ "echo": { "a": 1 } }));
    assert_eq!(second["error"]["code"], json!(-32602));
    assert_eq!(second["error"]["message"], json!("bad params"));
}

#[tokio::test]
async fn run_handles_parse_and_protocol_errors() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client.write_all(b"not-json\n").await.unwrap();
    client
        .write_all(br#"{"id":3,"params":null}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let responses = output
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses[0]["error"]["code"], json!(-32700));
    assert_eq!(responses[1]["id"], json!(3));
    assert_eq!(responses[1]["error"]["code"], json!(-32600));
    assert_eq!(
        responses[1]["error"]["message"],
        json!("missing or invalid jsonrpc version")
    );
}

#[tokio::test]
async fn bidi_requests_take_over_the_stream() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"{"jsonrpc":"2.0","id":1,"method":"bidi","params":{"n":7}}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    assert_eq!(
        output,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n{\"stream\":{\"n\":7}}\n"
    );
}

#[tokio::test]
async fn private_helpers_map_errors_and_missing_streams() {
    let (_client, server) = tokio::io::duplex(64);
    let mut session = SessionFixture::json(server, SessionHandler);
    let ok = ResponseCodec::success(Some(json!(9)), json!(1));
    assert_eq!(ok.jsonrpc.as_deref(), Some("2.0"));
    assert_eq!(ok.id, Some(json!(9)));
    assert_eq!(ok.result, Some(json!(1)));
    assert!(ok.error.is_none());
    let proto = ResponseCodec::wire_error(Some(json!(2)), Error::Protocol("bad"));
    assert_eq!(proto.id, Some(json!(2)));
    assert!(proto.result.is_none());
    let proto_err = proto.error.expect("protocol error payload");
    assert_eq!(proto_err.code, -32600);
    assert_eq!(proto_err.message, "bad");
    let io_err = ResponseCodec::handler_error(
        Some(json!(2)),
        Error::Io(std::io::Error::other("secret disk path")),
    )
    .error
    .expect("io error payload");
    assert_eq!(io_err.code, -32603);
    assert_eq!(io_err.message, "internal server error");
    let params_err = ResponseCodec::handler_error(Some(json!(2)), Error::invalid_params("bad"))
        .error
        .expect("invalid params payload");
    assert_eq!(params_err.code, -32602);
    assert_eq!(params_err.message, "bad");
    let msgpack_err =
        ResponseCodec::wire_error(Some(json!(2)), Error::Msgpack("bad msgpack".to_string()))
            .error
            .expect("msgpack error payload");
    assert_eq!(msgpack_err.code, -32700);
    assert_eq!(msgpack_err.message, "bad msgpack");
    let handler_json_err = ResponseCodec::handler_error(
        Some(json!(2)),
        Error::Json(serde::de::Error::custom("internal serialize error")),
    )
    .error
    .expect("handler json error payload");
    assert_eq!(handler_json_err.code, -32603);
    assert_eq!(handler_json_err.message, "internal server error");
    let handler_proto_err =
        ResponseCodec::handler_error(Some(json!(2)), Error::Protocol("internal client closed"))
            .error
            .expect("handler protocol error payload");
    assert_eq!(handler_proto_err.code, -32603);
    assert_eq!(handler_proto_err.message, "internal server error");
    session.writer = None;
    assert!(matches!(
        session.write_result(Some(json!(1)), Value::Null).await,
        Err(Error::Protocol("missing stream"))
    ));
    let request = super::super::ParsedRequest {
        id: Some(json!(1)),
        method: "bidi".to_string(),
        params: Value::Null,
    };
    assert!(matches!(
        session.handle_request(request).await,
        Err(Error::Protocol("missing stream"))
    ));
    session.reader = None;
    session.run().await.unwrap();
}

#[tokio::test]
async fn run_handles_empty_batch_with_single_error() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client.write_all(b"[]\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let value: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    assert!(
        value.is_object(),
        "empty batch must yield a single error object"
    );
    assert_eq!(value["id"], json!(Value::Null));
    assert_eq!(value["error"]["code"], json!(-32600));
    assert_eq!(value["error"]["message"], json!("empty batch"));
}

#[tokio::test]
async fn run_handles_mixed_batch_and_silences_notifications() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(
            br#"[{"jsonrpc":"2.0","id":1,"method":"ok","params":{"a":1}},{"jsonrpc":"2.0","method":"notify","params":1}]"#,
        )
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
    assert_eq!(items[0]["result"], json!({ "echo": { "a": 1 } }));
}

#[tokio::test]
async fn run_marks_invalid_batch_elements() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"[{"jsonrpc":"2.0","id":1,"method":"ok","params":null},42,"bad"]"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let value: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    let items = value.as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["id"], json!(1));
    assert_eq!(items[0]["result"], json!({ "echo": null }));
    assert_eq!(items[1]["error"]["code"], json!(-32600));
    assert_eq!(
        items[1]["error"]["message"],
        json!("request must be an object")
    );
    assert_eq!(items[2]["error"]["code"], json!(-32600));
    assert_eq!(
        items[2]["error"]["message"],
        json!("request must be an object")
    );
}

#[tokio::test]
async fn run_rejects_bidi_methods_in_batches() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"[{"jsonrpc":"2.0","id":7,"method":"bidi","params":null}]"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let value: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    let items = value.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], json!(7));
    assert_eq!(items[0]["error"]["code"], json!(-32600));
    assert_eq!(
        items[0]["error"]["message"],
        json!("bidi method not allowed in batch")
    );
}

#[tokio::test]
async fn run_continues_after_frame_too_large_errors() {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    let mut oversized = vec![b'x'; MAX_FRAME_LEN + 1];
    oversized.push(b'\n');
    client.write_all(&oversized).await.unwrap();
    client
        .write_all(br#"{"jsonrpc":"2.0","id":1,"method":"ok","params":null}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let responses = output
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["error"]["code"], json!(-32700));
    assert_eq!(
        responses[0]["error"]["message"],
        json!(format!(
            "frame exceeds maximum length {} bytes (json)",
            MAX_FRAME_LEN
        ))
    );
    assert_eq!(responses[1]["id"], json!(1));
    assert_eq!(responses[1]["result"], json!({ "echo": null }));
}

#[tokio::test]
async fn run_reports_missing_method() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"{"jsonrpc":"2.0","id":5,"params":null}"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    let value: serde_json::Value = serde_json::from_str(output.trim()).unwrap();
    assert_eq!(value["id"], json!(5));
    assert_eq!(value["error"]["code"], json!(-32600));
    assert_eq!(value["error"]["message"], json!("missing method"));
}

#[tokio::test]
async fn run_silences_bidi_notifications_in_batches() {
    let (mut client, server) = tokio::io::duplex(512);
    let mut session = SessionFixture::json(server, SessionHandler);
    let task = tokio::spawn(async move { session.run().await.unwrap() });
    client
        .write_all(br#"[{"jsonrpc":"2.0","method":"bidi","params":null}]"#)
        .await
        .unwrap();
    client.write_all(b"\n").await.unwrap();
    client.shutdown().await.unwrap();
    let mut output = String::new();
    client.read_to_string(&mut output).await.unwrap();
    task.await.unwrap();
    assert!(
        output.is_empty(),
        "bidi notification in a batch must be silent"
    );
}

#[tokio::test]
async fn run_propagates_non_decode_read_errors() {
    let stream = tokio::io::join(ErrorReader, tokio::io::sink());
    let mut session = SessionFixture::json(stream, SessionHandler);
    let err = session.run().await.unwrap_err();
    assert!(
        matches!(
            &err,
            Error::Io(io_err)
                if io_err.kind() == std::io::ErrorKind::BrokenPipe
                    && io_err.to_string().contains("read failure")
        ),
        "unexpected error: {err:?}"
    );
}
