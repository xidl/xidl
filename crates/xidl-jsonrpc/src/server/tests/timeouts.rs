use super::support::StreamQueueListener;
use crate::{Error, Handler, Server};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct EchoAndBidiHandler {
    bidi_invocations: Arc<AtomicUsize>,
}

impl EchoAndBidiHandler {
    fn new() -> Self {
        Self {
            bidi_invocations: Arc::new(AtomicUsize::new(0)),
        }
    }
}

#[async_trait::async_trait]
impl Handler for EchoAndBidiHandler {
    async fn handle(&self, _method: &str, params: Value) -> Result<Value, Error> {
        Ok(params)
    }

    fn accepts_bidi(&self, method: &str) -> bool {
        method == "bidi_noop"
    }

    async fn validate_bidi(&self, _method: &str, _params: &Value) -> Result<(), Error> {
        self.bidi_invocations.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn handle_bidi(
        &self,
        _method: &str,
        _params: Value,
        _stream: crate::stream::ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        self.bidi_invocations.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn stalled_stream_writer_timeout_frees_connection_slot() {
    struct BurstStreamHandler {
        write_err: Arc<std::sync::Mutex<Option<Error>>>,
    }

    #[async_trait::async_trait]
    impl Handler for BurstStreamHandler {
        async fn handle(&self, _method: &str, params: Value) -> Result<Value, Error> {
            Ok(params)
        }

        fn accepts_bidi(&self, method: &str) -> bool {
            method == "burst"
        }

        async fn handle_bidi(
            &self,
            _method: &str,
            _params: Value,
            mut stream: crate::stream::ReaderWriter<Value, Value>,
        ) -> Result<(), Error> {
            let chunk = json!({ "data": "z".repeat(256) });
            for _ in 0..256 {
                if let Err(err) = stream.write(chunk.clone()).await {
                    *self.write_err.lock().unwrap() = Some(err.clone_for_broadcast());
                    return Err(err);
                }
            }
            stream.close().await
        }
    }

    let write_err = Arc::new(std::sync::Mutex::new(None));
    let captured_err = Arc::clone(&write_err);
    // Small duplex buffer so the unread client fills the write buffer immediately.
    let (mut c1, s1) = tokio::io::duplex(128);
    let (c2, s2) = tokio::io::duplex(1024);
    let listener = StreamQueueListener::new(vec![Box::new(s1), Box::new(s2)]);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(BurstStreamHandler {
                write_err: captured_err,
            })
            .with_listener(listener)
            .with_max_connections(1)
            .with_write_timeout(Duration::from_millis(60))
            .serve()
            .await
    });

    // Client 1 requests the stream and NEVER reads after sending the request.
    c1.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"burst\",\"params\":null}\n")
        .await
        .unwrap();

    // Client 2 must acquire the freed max_connections=1 slot promptly once c1's
    // stalled stream writer times out.
    let mut client2 = crate::Client::new(c2);
    let reply: Value = tokio::time::timeout(Duration::from_secs(2), client2.call("echo", json!(7)))
        .await
        .expect("stalled stream timeout must free max_connections=1 slot for client 2")
        .unwrap();
    assert_eq!(reply, json!(7));
    drop(client2);
    drop(c1);
    serve.await.unwrap().unwrap();

    let recorded = write_err
        .lock()
        .unwrap()
        .take()
        .expect("stalled writer must surface error to stream.write()");
    assert!(
        recorded.is_timeout(),
        "expected preserved timeout error from stalled stream writer, got: {recorded:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn slowloris_read_timeout_and_idle_timeout_close_sessions() {
    // (a) Slowloris partial frame times out and frees max_connections=1 slot.
    let (mut c1, s1) = tokio::io::duplex(512);
    let (c2, s2) = tokio::io::duplex(512);
    let errors = Arc::new(std::sync::Mutex::new(Vec::<(bool, String)>::new()));
    let captured = Arc::clone(&errors);
    let listener = StreamQueueListener::new(vec![Box::new(s1), Box::new(s2)]);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(EchoAndBidiHandler::new())
            .with_listener(listener)
            .with_max_connections(1)
            .with_read_timeout(Duration::from_millis(60))
            .with_session_error_handler(move |err| {
                captured
                    .lock()
                    .unwrap()
                    .push((err.is_timeout(), err.to_string()));
            })
            .serve()
            .await
    });

    // Send incomplete frame without newline and stall.
    c1.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1")
        .await
        .unwrap();
    let mut client2 = crate::Client::new(c2);
    let reply: Value = tokio::time::timeout(Duration::from_secs(2), client2.call("echo", json!(9)))
        .await
        .expect("read_timeout must evict slowloris client and free slot")
        .unwrap();
    assert_eq!(reply, json!(9));
    drop(client2);
    drop(c1);
    serve.await.unwrap().unwrap();
    {
        let recorded = errors.lock().unwrap();
        assert!(
            recorded
                .iter()
                .any(|(is_timeout, msg)| *is_timeout && msg.contains("frame read timeout")),
            "read_timeout must report frame read timeout to on_session_error: {recorded:?}"
        );
    }

    // (b) Idle timeout disconnects an idle client after serving an initial request,
    // without disconnecting while an active request is still executing.
    struct SlowHandler;

    #[async_trait::async_trait]
    impl Handler for SlowHandler {
        async fn handle(&self, _method: &str, params: Value) -> Result<Value, Error> {
            tokio::time::sleep(Duration::from_millis(120)).await;
            Ok(params)
        }
    }

    let (client_stream, server_stream) = tokio::io::duplex(512);
    let idle_errors = Arc::new(std::sync::Mutex::new(Vec::<(bool, String)>::new()));
    let captured_idle = Arc::clone(&idle_errors);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(SlowHandler)
            .with_stream(server_stream)
            .with_idle_timeout(Some(Duration::from_millis(60)))
            .with_session_error_handler(move |err| {
                captured_idle
                    .lock()
                    .unwrap()
                    .push((err.is_timeout(), err.to_string()));
            })
            .serve()
            .await
    });

    let mut client = crate::Client::new(client_stream);
    // Handler sleeps 120ms (> 60ms idle_timeout), proving active calls are not evicted.
    assert_eq!(
        client.call::<_, Value>("slow", json!(1)).await.unwrap(),
        json!(1)
    );
    // Now idle for 60ms -> session terminates with idle timeout.
    tokio::time::timeout(Duration::from_secs(2), serve)
        .await
        .expect("idle connection must be closed after idle_timeout")
        .unwrap()
        .unwrap();
    let recorded_idle = idle_errors.lock().unwrap();
    assert!(
        recorded_idle
            .iter()
            .any(|(is_timeout, msg)| *is_timeout && msg.contains("idle timeout")),
        "idle_timeout must report idle timeout to on_session_error: {recorded_idle:?}"
    );
    drop(client);
}

#[tokio::test]
async fn notification_to_bidi_is_rejected_without_calling_handler_or_taking_stream() {
    let handler = EchoAndBidiHandler::new();
    let bidi_calls = Arc::clone(&handler.bidi_invocations);
    let (mut client_stream, server_stream) = tokio::io::duplex(1024);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(handler)
            .with_stream(server_stream)
            .serve()
            .await
    });

    // Send a notification targeting a bidi method followed by a normal unary call.
    client_stream
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"bidi_noop\",\"params\":null}\n")
        .await
        .unwrap();
    client_stream
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"echo\",\"params\":\"ok\"}\n")
        .await
        .unwrap();
    client_stream.shutdown().await.unwrap();

    let mut output = String::new();
    client_stream.read_to_string(&mut output).await.unwrap();
    serve.await.unwrap().unwrap();

    assert_eq!(
        bidi_calls.load(Ordering::SeqCst),
        0,
        "notification to bidi method must never invoke validate_bidi or handle_bidi"
    );
    let lines: Vec<Value> = output
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["id"], json!(10));
    assert_eq!(lines[0]["result"], json!("ok"));
}
