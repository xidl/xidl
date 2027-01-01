use super::support::StreamQueueListener;
use crate::{ConcurrentClient, Error, ErrorCode, Handler, Server};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Notify;

struct HardeningHandler {
    sibling_entered: Arc<Notify>,
    sibling_release: Arc<Notify>,
}

impl HardeningHandler {
    fn new() -> Self {
        Self {
            sibling_entered: Arc::new(Notify::new()),
            sibling_release: Arc::new(Notify::new()),
        }
    }
}

#[async_trait::async_trait]
impl Handler for HardeningHandler {
    async fn handle(&self, method: &str, params: Value) -> Result<Value, Error> {
        match method {
            "panic" => panic!("deliberate unary handler panic"),
            "sibling" => {
                self.sibling_entered.notify_one();
                self.sibling_release.notified().await;
                Ok(json!({ "ok": params }))
            }
            "oversized" => Ok(json!({ "payload": "x".repeat(1024) })),
            "echo" => Ok(params),
            _ => Err(Error::method_not_found(method)),
        }
    }

    fn accepts_bidi(&self, method: &str) -> bool {
        matches!(method, "bidi_validate_panic" | "bidi_handle_panic")
    }

    async fn validate_bidi(&self, method: &str, _params: &Value) -> Result<(), Error> {
        if method == "bidi_validate_panic" {
            panic!("deliberate bidi validator panic");
        }
        Ok(())
    }

    async fn handle_bidi(
        &self,
        method: &str,
        _params: Value,
        _stream: crate::stream::ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        if method == "bidi_handle_panic" {
            panic!("deliberate bidi handler panic");
        }
        Ok(())
    }
}

#[tokio::test]
async fn panicking_handler_is_isolated_and_keeps_concurrent_and_subsequent_calls_alive() {
    let handler = HardeningHandler::new();
    let entered = Arc::clone(&handler.sibling_entered);
    let release = Arc::clone(&handler.sibling_release);
    let errors = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let captured = Arc::clone(&errors);

    let (client_stream, server_stream) = tokio::io::duplex(4096);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(handler)
            .with_stream(server_stream)
            .with_session_error_handler(move |err| {
                captured.lock().unwrap().push(err.to_string());
            })
            .serve()
            .await
    });

    let client = Arc::new(ConcurrentClient::new(client_stream));
    let sibling = tokio::spawn({
        let client = Arc::clone(&client);
        async move { client.call::<_, Value>("sibling", json!("alive")).await }
    });
    entered.notified().await;

    // Trigger panic while sibling call is in flight on the same connection.
    let err = client
        .call::<_, Value>("panic", Value::Null)
        .await
        .expect_err("panicking handler must return InternalError");
    assert!(matches!(
        err,
        Error::Rpc {
            code: ErrorCode::InternalError,
            ref message,
            data: None,
        } if message == "internal server error"
    ));

    // Release sibling call and verify it succeeds.
    release.notify_one();
    let sibling_reply = sibling.await.unwrap().expect("sibling call must survive");
    assert_eq!(sibling_reply, json!({ "ok": "alive" }));

    // Panicking validate_bidi also stays isolated on the same connection.
    let validate_err = client
        .call::<_, Value>("bidi_validate_panic", Value::Null)
        .await
        .expect_err("panicking validate_bidi must return InternalError");
    assert!(matches!(
        validate_err,
        Error::Rpc {
            code: ErrorCode::InternalError,
            ref message,
            data: None,
        } if message == "internal server error"
    ));

    // Subsequent call on the same ConcurrentClient succeeds.
    let echo: Value = client
        .call("echo", json!({ "still": "working" }))
        .await
        .expect("subsequent call after panics must succeed");
    assert_eq!(echo, json!({ "still": "working" }));

    client.close().await.unwrap();
    serve.await.unwrap().unwrap();
    let recorded = errors.lock().unwrap();
    assert_eq!(
        recorded.len(),
        2,
        "both handler and bidi-validator panics must notify on_session_error: {recorded:?}"
    );
    assert!(
        recorded
            .iter()
            .any(|msg| msg.contains("server handler panicked"))
    );
    assert!(
        recorded
            .iter()
            .any(|msg| msg.contains("server bidi validator panicked"))
    );
}

#[tokio::test]
async fn panicking_handle_bidi_emits_stream_error_frame_and_keeps_server_alive() {
    let errors = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let captured = Arc::clone(&errors);
    let (c1, s1) = tokio::io::duplex(2048);
    let (c2, s2) = tokio::io::duplex(2048);
    let listener = StreamQueueListener::new(vec![Box::new(s1), Box::new(s2)]);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(HardeningHandler::new())
            .with_listener(listener)
            .with_session_error_handler(move |err| {
                captured.lock().unwrap().push(err.to_string());
            })
            .serve()
            .await
    });

    let mut reader = crate::stream::open_server_stream_client(c1, "bidi_handle_panic", Value::Null)
        .await
        .expect("handshake succeeds before handle_bidi runs");
    let err = reader
        .read()
        .await
        .expect("panicking handle_bidi must emit a terminal StreamErrorFrame")
        .expect_err("StreamErrorFrame must decode as Err");
    assert!(matches!(
        err,
        Error::Rpc {
            code: ErrorCode::InternalError,
            ref message,
            data: None,
        } if message == "internal server error"
    ));
    assert!(
        reader.read().await.is_none(),
        "stream must terminate cleanly after terminal StreamErrorFrame"
    );

    // Subsequent connection on the same server still succeeds.
    let mut client2 = crate::Client::new(c2);
    let reply: Value = client2.call("echo", json!(42)).await.unwrap();
    assert_eq!(reply, json!(42));
    drop(client2);
    serve.await.unwrap().unwrap();
    assert!(
        errors
            .lock()
            .unwrap()
            .iter()
            .any(|msg| msg.contains("bidi handler panicked")),
        "on_session_error must record bidi panic: {:?}",
        errors.lock().unwrap()
    );
}

#[tokio::test]
async fn oversized_response_returns_internal_error_without_dropping_connection() {
    let handler = HardeningHandler::new();
    let entered = Arc::clone(&handler.sibling_entered);
    let release = Arc::clone(&handler.sibling_release);
    let (client_stream, server_stream) = tokio::io::duplex(4096);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(handler)
            .with_stream(server_stream)
            .with_max_frame_len(256)
            .serve()
            .await
    });

    let client = Arc::new(ConcurrentClient::new(client_stream));
    let sibling = tokio::spawn({
        let client = Arc::clone(&client);
        async move { client.call::<_, Value>("sibling", json!("ok")).await }
    });
    entered.notified().await;

    let err = client
        .call::<_, Value>("oversized", Value::Null)
        .await
        .expect_err("oversized response must return compact InternalError");
    assert!(matches!(
        err,
        Error::Rpc {
            code: ErrorCode::InternalError,
            ref message,
            ..
        } if message.contains("response exceeds maximum frame length")
    ));

    release.notify_one();
    assert_eq!(sibling.await.unwrap().unwrap(), json!({ "ok": "ok" }));
    assert_eq!(
        client
            .call::<_, Value>("echo", json!("after"))
            .await
            .unwrap(),
        json!("after")
    );

    client.close().await.unwrap();
    serve.await.unwrap().unwrap();
}
