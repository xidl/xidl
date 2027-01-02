use crate::Error;
use crate::stream::{open_bidi_server, open_server_stream_client};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct StreamEvent {
    seq: u32,
}

#[tokio::test]
async fn write_stream_streams_typed_items_propagates_errors_and_decodes_json() {
    let (client, server) = tokio::io::duplex(2048);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 256];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let bidi = open_bidi_server(server);
        let source = crate::stream::boxed(async_stream::try_stream! {
            yield StreamEvent { seq: 1 };
            yield StreamEvent { seq: 2 };
        });
        bidi.write_stream(source).await.unwrap();
    });

    let mut reader = open_server_stream_client(client, "events", json!({}))
        .await
        .unwrap()
        .decode_json::<StreamEvent>();
    assert_eq!(
        reader.read().await.unwrap().unwrap(),
        StreamEvent { seq: 1 }
    );
    assert_eq!(
        reader.read().await.unwrap().unwrap(),
        StreamEvent { seq: 2 }
    );
    assert!(reader.read().await.is_none());
    server_task.await.unwrap();

    // Error yielded by source must be transmitted as a terminal error frame with full metadata.
    let (client, server) = tokio::io::duplex(2048);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 256];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let bidi = open_bidi_server(server);
        let source = crate::stream::boxed(async_stream::try_stream! {
            yield StreamEvent { seq: 10 };
            Err(Error::custom(503, "source failed", Some(json!({"retry": true}))))?;
        });
        bidi.write_stream(source).await.unwrap();
    });

    let mut reader = open_server_stream_client(client, "events", json!({}))
        .await
        .unwrap()
        .decode_json::<StreamEvent>();
    assert_eq!(
        reader.read().await.unwrap().unwrap(),
        StreamEvent { seq: 10 }
    );
    let err = reader
        .read()
        .await
        .expect("terminal error item")
        .expect_err("source error must propagate");
    assert!(matches!(
        err,
        Error::Rpc {
            code: crate::ErrorCode::Custom(503),
            message,
            data,
        } if message == "source failed" && data == Some(json!({"retry": true}))
    ));
    assert!(reader.read().await.is_none());
    server_task.await.unwrap();

    // decode_json must surface Error::Json on schema mismatch followed by EOF.
    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 256];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        server
            .write_all(b"{\"seq\":\"not-a-number\"}\n")
            .await
            .unwrap();
        server.shutdown().await.unwrap();
    });
    let mut reader = open_server_stream_client(client, "events", json!({}))
        .await
        .unwrap()
        .decode_json::<StreamEvent>();
    let decode_err = reader
        .read()
        .await
        .expect("decode failure item")
        .expect_err("type mismatch must fail decode_json");
    assert!(matches!(decode_err, Error::Json(_)));
    assert!(reader.read().await.is_none());
    server_task.await.unwrap();
}

#[tokio::test]
async fn write_stream_drops_idle_source_promptly_on_client_disconnect_and_shutdown() {
    struct DropSignal(Option<tokio::sync::oneshot::Sender<()>>);
    impl Drop for DropSignal {
        fn drop(&mut self) {
            if let Some(tx) = self.0.take() {
                let _ = tx.send(());
            }
        }
    }

    // (a) Client drops idle server-stream connection: server source drops promptly.
    let (dropped_tx, mut dropped_rx) = tokio::sync::oneshot::channel();
    let (client, server) = tokio::io::duplex(2048);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 256];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let bidi = open_bidi_server(server);
        let source = crate::stream::boxed(async_stream::try_stream! {
            let _guard = DropSignal(Some(dropped_tx));
            yield StreamEvent { seq: 1 };
            std::future::pending::<()>().await;
        });
        bidi.write_stream(source).await.unwrap();
    });

    let mut reader = open_server_stream_client(client, "events", json!({}))
        .await
        .unwrap()
        .decode_json::<StreamEvent>();
    assert_eq!(
        reader.read().await.unwrap().unwrap(),
        StreamEvent { seq: 1 }
    );
    assert!(
        dropped_rx.try_recv().is_err(),
        "source must stay alive while client keeps connection open"
    );
    drop(reader);
    tokio::time::timeout(std::time::Duration::from_secs(1), dropped_rx)
        .await
        .expect("server source must drop promptly when client disconnects")
        .expect("drop signal sent");
    tokio::time::timeout(std::time::Duration::from_secs(1), server_task)
        .await
        .expect("write_stream must exit promptly on client disconnect")
        .unwrap();

    // (b) Corrupt client frame terminates write_stream and drops source promptly.
    let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();
    let (client, server) = tokio::io::duplex(2048);
    let server_task = tokio::spawn(async move {
        let bidi = open_bidi_server(server);
        let source = crate::stream::boxed(async_stream::try_stream! {
            let _guard = DropSignal(Some(dropped_tx));
            yield StreamEvent { seq: 3 };
            std::future::pending::<()>().await;
        });
        bidi.write_stream(source).await.unwrap();
    });
    let (client_read, mut client_write) = tokio::io::split(client);
    let mut reader = tokio::io::BufReader::new(client_read);
    let first: StreamEvent = crate::codec::Codec::json()
        .read(&mut reader)
        .await
        .unwrap()
        .expect("first event");
    assert_eq!(first, StreamEvent { seq: 3 });
    client_write.write_all(b"{invalid-json\n").await.unwrap();
    client_write.flush().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), dropped_rx)
        .await
        .expect("corrupt client frame must drop server source promptly")
        .expect("drop signal sent");
    tokio::time::timeout(std::time::Duration::from_secs(1), server_task)
        .await
        .expect("write_stream must exit promptly on corrupt client frame")
        .unwrap();

    // (c) Stray valid client frame is ignored while stream stays open, then shutdown drops source.
    let (dropped_tx, mut dropped_rx) = tokio::sync::oneshot::channel();
    let (next_tx, next_rx) = tokio::sync::oneshot::channel();
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let (client, server) = tokio::io::duplex(2048);
    let (client_read, mut client_write) = tokio::io::split(client);
    let server_task = tokio::spawn(async move {
        let (bidi, _shared) = crate::stream::ServerBidiStream::open(
            server,
            crate::stream::ServerBidiConfig {
                codec: crate::codec::Codec::json(),
                write_timeout: None,
                shutdown: Some(shutdown_rx),
            },
        );
        let source = crate::stream::boxed(async_stream::try_stream! {
            let _guard = DropSignal(Some(dropped_tx));
            yield StreamEvent { seq: 7 };
            let _ = next_rx.await;
            yield StreamEvent { seq: 8 };
            std::future::pending::<()>().await;
        });
        bidi.write_stream(source).await.unwrap();
    });

    let mut reader = tokio::io::BufReader::new(client_read);
    let first: StreamEvent = crate::codec::Codec::json()
        .read(&mut reader)
        .await
        .unwrap()
        .expect("first event");
    assert_eq!(first, StreamEvent { seq: 7 });

    // Write stray frame before unblocking seq: 8; biased select consumes it before yielding seq: 8.
    client_write
        .write_all(b"{\"ignore\":true}\n")
        .await
        .unwrap();
    client_write.flush().await.unwrap();
    let _ = next_tx.send(());
    let second: StreamEvent = crate::codec::Codec::json()
        .read(&mut reader)
        .await
        .unwrap()
        .expect("second event after stray client frame");
    assert_eq!(second, StreamEvent { seq: 8 });
    assert!(
        dropped_rx.try_recv().is_err(),
        "source must remain alive after stray client frame"
    );

    let _ = shutdown_tx.send(true);
    tokio::time::timeout(std::time::Duration::from_secs(1), dropped_rx)
        .await
        .expect("server source must drop promptly on server shutdown")
        .expect("drop signal sent");
    tokio::time::timeout(std::time::Duration::from_secs(1), server_task)
        .await
        .expect("write_stream must exit promptly on server shutdown")
        .unwrap();
    assert!(
        crate::codec::Codec::json()
            .read::<_, serde_json::Value>(&mut reader)
            .await
            .unwrap()
            .is_none(),
        "client must observe clean EOF after server shutdown"
    );
}

#[tokio::test]
async fn write_stream_cleans_up_backpressured_slow_consumer_on_disconnect_without_timeout() {
    struct DropSignal(Option<tokio::sync::oneshot::Sender<()>>);
    impl Drop for DropSignal {
        fn drop(&mut self) {
            if let Some(tx) = self.0.take() {
                let _ = tx.send(());
            }
        }
    }

    let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();
    let (client, server) = tokio::io::duplex(64);
    let (client_read, mut client_write) = tokio::io::split(client);
    let server_task = tokio::spawn(async move {
        let bidi = open_bidi_server(server);
        let source = crate::stream::boxed(async_stream::try_stream! {
            let _guard = DropSignal(Some(dropped_tx));
            for seq in 0_u32..500 {
                yield serde_json::json!({ "seq": seq, "pad": "x".repeat(128) });
            }
        });
        bidi.write_stream(source).await
    });

    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert!(
        !server_task.is_finished(),
        "server stream must be parked under slow-consumer backpressure"
    );

    client_write.shutdown().await.unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(1), dropped_rx)
        .await
        .expect("backpressured server source must drop promptly on client half-close")
        .expect("drop signal sent");
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(1), server_task)
        .await
        .expect("write_stream must exit promptly without hanging on stalled write")
        .unwrap();
    assert!(
        outcome.is_ok(),
        "client disconnect during active stream must exit cleanly: {outcome:?}"
    );
    drop(client_read);
}
