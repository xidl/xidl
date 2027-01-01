use crate::{Error, ErrorCode, Server};
use serde_json::Value;

#[tokio::test]
async fn builder_with_max_frame_len_roundtrips_and_rejects_oversized() {
    struct EchoHandler;

    #[async_trait::async_trait]
    impl crate::Handler for EchoHandler {
        async fn handle(&self, _method: &str, params: Value) -> Result<Value, Error> {
            Ok(params)
        }
    }

    let (client_stream, server_stream) = tokio::io::duplex(64 * 1024);
    let large_limit = 5 * 1024 * 1024;
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(EchoHandler)
            .with_stream(server_stream)
            .with_max_frame_len(large_limit)
            .serve()
            .await
    });

    let mut client = crate::Client::new(client_stream).with_max_frame_len(large_limit);
    let big = "a".repeat(4 * 1024 * 1024 + 4096);
    let reply: Value = client.call("echo", serde_json::json!(big)).await.unwrap();
    assert_eq!(reply.as_str().map(str::len), Some(4 * 1024 * 1024 + 4096));
    drop(client);
    serve.await.unwrap().unwrap();

    let (client_stream, server_stream) = tokio::io::duplex(1024);
    let serve = tokio::spawn(async move {
        Server::builder()
            .with_service(EchoHandler)
            .with_stream(server_stream)
            .with_max_frame_len(256)
            .serve()
            .await
    });

    let mut client = crate::Client::new(client_stream);
    let err = client
        .call::<_, Value>("echo", serde_json::json!("x".repeat(300)))
        .await
        .expect_err("server must reject request exceeding custom max_frame_len");
    assert!(matches!(
        err,
        Error::Rpc {
            code: ErrorCode::ParseError,
            ref message,
            ..
        } if message.contains("256")
    ));
    drop(client);
    serve.await.unwrap().unwrap();
}
