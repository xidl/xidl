//! Oversized frame handling and frame-limit recovery.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn oversized_json_frame_is_rejected_and_server_recovers() {
    let (mut reader, mut writer) = open_raw_pair("oversized").await;
    let oversized = format!("{}\n", "x".repeat(4 * 1024 * 1024 + 64));
    writer
        .write_all(oversized.as_bytes())
        .await
        .expect("write oversized line");
    write_json_line(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 8, "method": "echo", "params": "ok" }),
    )
    .await
    .expect("write follow-up call");

    let first = read_response(&mut reader).await;
    assert_eq!(first["id"], Value::Null);
    assert_eq!(first["error"]["code"], json!(-32700));
    let message = first["error"]["message"].as_str().expect("error message");
    assert!(
        message.contains("frame exceeds maximum length"),
        "expected frame-limit error message, got: {message:?}"
    );
    let message = first["error"]["message"].as_str().expect("error message");
    assert!(
        message.contains("frame exceeds maximum length") && message.contains("4194304"),
        "oversized frame must report the frame limit, got: {message:?}"
    );

    let second = read_response(&mut reader).await;
    assert_eq!(second["id"], json!(8));
    assert_eq!(second["result"], json!("ok"));
}

/// Builds a valid JSON-RPC echo request whose wire line is exactly `len` bytes
/// (excluding the newline), padding `params` with `x` characters. Returns the
/// line and the number of padding characters it carries.
fn json_line_of_exact_len(len: usize) -> (String, usize) {
    let head = r#"{"jsonrpc":"2.0","id":1,"method":"echo","params":""#;
    let tail = r#""}"#;
    let content = len - head.len() - tail.len();
    assert!(content > 0, "target length {len} leaves no params padding");
    let mut line = String::with_capacity(len);
    line.push_str(head);
    line.push_str(&"x".repeat(content));
    line.push_str(tail);
    assert_eq!(line.len(), len);
    (line, content)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exact_max_json_frame_is_accepted() {
    let (mut reader, mut writer) = open_raw_pair("exact-max").await;
    let max = 4 * 1024 * 1024;
    let (mut exact, padding) = json_line_of_exact_len(max);
    exact.push('\n');
    writer
        .write_all(exact.as_bytes())
        .await
        .expect("write exact-max line");
    write_json_line(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 9, "method": "echo", "params": "ok" }),
    )
    .await
    .expect("write follow-up call");

    let responses = [
        read_response(&mut reader).await,
        read_response(&mut reader).await,
    ];
    let padded = responses
        .iter()
        .find(|response| response["id"] == json!(1))
        .expect("exact-max response must be present");
    assert_eq!(
        padded["result"].as_str().map(str::len),
        Some(padding),
        "params padding must round-trip in full"
    );

    let follow_up = responses
        .iter()
        .find(|response| response["id"] == json!(9))
        .expect("follow-up response must be present");
    assert_eq!(follow_up["result"], json!("ok"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn multi_chunk_oversized_json_line_does_not_smuggle_tail_request() {
    let (mut reader, mut writer) = open_raw_pair("oversized-smuggle").await;
    let smuggled_line = format!(
        "{}{{\"jsonrpc\":\"2.0\",\"id\":77,\"method\":\"echo\",\"params\":\"smuggled\"}}\n",
        " ".repeat(4 * 1024 * 1024 + 24 * 1024)
    );
    writer
        .write_all(smuggled_line.as_bytes())
        .await
        .expect("write oversized line with smuggled tail");
    write_json_line(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 88, "method": "echo", "params": "clean" }),
    )
    .await
    .expect("write clean follow-up call");

    let first = read_response(&mut reader).await;
    assert_eq!(first["id"], Value::Null);
    assert_eq!(first["error"]["code"], json!(-32700));
    let message = first["error"]["message"].as_str().expect("error message");
    assert!(
        message.contains("frame exceeds maximum length"),
        "expected frame-limit error message, got: {message:?}"
    );

    let second = read_response(&mut reader).await;
    assert_eq!(
        second["id"],
        json!(88),
        "smuggled tail id=77 must never be executed, got: {second}"
    );
    assert_eq!(second["result"], json!("clean"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_max_frame_len_allows_large_frames_and_rejects_over_limit() {
    let custom_limit = 5 * 1024 * 1024;
    let uri = format!("inproc://{}", random_endpoint("custom-max-frame"));
    let serve_uri = uri.clone();
    let server = tokio::spawn(async move {
        Server::builder()
            .with_service(EchoHandler)
            .with_max_frame_len(custom_limit)
            .serve_on(&serve_uri)
            .await
    });

    let stream = connect_with_retry(&uri).await.expect("connect inproc");
    let mut client = xidl_jsonrpc::Client::new(stream).with_max_frame_len(custom_limit);
    let big = "b".repeat(4 * 1024 * 1024 + 8192);
    let echoed: String = client
        .call("echo", json!(big))
        .await
        .expect("payload above default 4MiB must round-trip under custom 5MiB limit");
    assert_eq!(echoed.len(), 4 * 1024 * 1024 + 8192);

    let err = client
        .call::<_, String>("echo", json!("c".repeat(custom_limit + 128)))
        .await
        .expect_err("payload above custom 5MiB limit must fail");
    assert!(matches!(
        err,
        Error::FrameTooLarge {
            max,
            framing: "json"
        } if max == custom_limit
    ));

    drop(client);
    server.abort();
    let _ = server.await;
}
