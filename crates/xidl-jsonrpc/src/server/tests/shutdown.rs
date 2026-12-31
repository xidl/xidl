use super::support::{BlockingHandler, StreamQueueListener, StubHandler};
use crate::server::runtime::Server;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc};

struct TransientThenStreamListener {
    step: tokio::sync::Mutex<u8>,
    stream: tokio::sync::Mutex<Option<Box<dyn crate::transport::Stream + Unpin + Send + 'static>>>,
}

#[async_trait::async_trait]
impl crate::transport::Listener for TransientThenStreamListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(
        Box<dyn crate::transport::Stream + Unpin + Send + 'static>,
        std::net::SocketAddr,
    )> {
        let mut step = self.step.lock().await;
        match *step {
            0 => {
                *step = 1;
                Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionAborted,
                    "transient client abort",
                ))
            }
            1 => {
                *step = 2;
                let stream = self.stream.lock().await.take().expect("queued stream");
                Ok((stream, std::net::SocketAddr::from(([127, 0, 0, 1], 0))))
            }
            _ => std::future::pending().await,
        }
    }
}

#[tokio::test]
async fn serve_with_shutdown_ignores_transient_accept_errors_and_drains_in_flight() {
    let (entered_tx, mut entered_rx) = mpsc::channel(2);
    let release = Arc::new(Semaphore::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let (client_stream, server_stream) = tokio::io::duplex(1024);
    let listener = TransientThenStreamListener {
        step: tokio::sync::Mutex::new(0),
        stream: tokio::sync::Mutex::new(Some(Box::new(server_stream))),
    };
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = Server::builder()
        .with_service(BlockingHandler::new(entered_tx, release.clone(), active))
        .with_listener(listener)
        .build()
        .await
        .unwrap();
    let task = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let call = tokio::spawn(async move {
        let mut client = crate::Client::new(client_stream);
        let value: Value = client.call("hold", json!(1)).await.unwrap();
        assert_eq!(value, Value::Null);
    });

    tokio::time::timeout(Duration::from_secs(2), entered_rx.recv())
        .await
        .expect("request must reach handler after transient accept error")
        .expect("entered channel open");

    // Trigger shutdown while the request is still in flight; server must drain.
    let _ = shutdown_tx.send(());
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert!(
        !task.is_finished(),
        "server must drain active session before exiting on shutdown"
    );

    release.add_permits(1);
    call.await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("server must exit once drained")
        .expect("join server")
        .expect("server exit ok");
}

#[tokio::test]
async fn server_builder_enforces_max_connections_and_max_batch_size() {
    // max_connections(1) defers accepting connection 2 until connection 1 finishes.
    let (c1, s1) = tokio::io::duplex(1024);
    let (c2, s2) = tokio::io::duplex(1024);
    let listener = StreamQueueListener::new(vec![Box::new(s1), Box::new(s2)]);
    let server = Server::builder()
        .with_service(StubHandler)
        .with_listener(listener)
        .with_max_connections(1)
        .with_max_batch_size(1)
        .build()
        .await
        .unwrap();
    let task = tokio::spawn(async move { server.serve().await });

    let mut client1 = crate::Client::new(c1);
    assert_eq!(
        client1.call::<_, Value>("ok", json!(1)).await.unwrap(),
        Value::Null
    );

    let call2 = tokio::spawn(async move {
        let mut c2 = c2;
        c2.write_all(
            br#"[{"jsonrpc":"2.0","id":1,"method":"ok"},{"jsonrpc":"2.0","id":2,"method":"ok"}]"#,
        )
        .await
        .unwrap();
        c2.write_all(b"\n").await.unwrap();
        c2.shutdown().await.unwrap();
        let mut out = String::new();
        c2.read_to_string(&mut out).await.unwrap();
        out
    });
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert!(
        !call2.is_finished(),
        "connection 2 must wait while max_connections=1 slot is occupied"
    );

    drop(client1);
    let output = tokio::time::timeout(Duration::from_secs(2), call2)
        .await
        .expect("connection 2 must be served after connection 1 closes")
        .unwrap();
    let value: Value = serde_json::from_str(output.trim()).unwrap();
    assert_eq!(value["id"], Value::Null);
    assert_eq!(value["error"]["code"], json!(-32600));
    assert_eq!(
        value["error"]["message"],
        json!("batch exceeds maximum size")
    );

    task.await.unwrap().unwrap();
}
