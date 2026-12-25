use super::support::{
    BlockingHandler, BrokenPipeListener, CountingReadStream, ReadErrorListener,
    SingleAcceptListener, StreamQueueListener, StubHandler,
};
use crate::server::runtime::Server;
#[cfg(all(feature = "transport-ipc", unix))]
use crate::transport::test_ipc::TempIpcPath;
use crate::{ConcurrentClient, Error};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore, mpsc};

#[tokio::test]
async fn builder_rejects_invalid_binding_configurations() {
    let err = match Server::builder().build().await {
        Ok(_) => panic!("expected missing listener"),
        Err(err) => err,
    };
    assert!(matches!(err, Error::Protocol("missing listener")));

    let err = match Server::builder()
        .with_listener(BrokenPipeListener)
        .with_endpoint("inproc://dup")
        .build()
        .await
    {
        Ok(_) => panic!("expected listener conflict"),
        Err(err) => err,
    };
    assert!(matches!(err, Error::Protocol("listener already set")));

    #[cfg(not(all(feature = "transport-ipc", unix)))]
    {
        let err = match Server::builder()
            .with_service(StubHandler)
            .serve_on("ipc://unsupported")
            .await
        {
            Ok(_) => panic!("expected unsupported transport"),
            Err(err) => err,
        };
        assert_eq!(
            err.to_string(),
            "io error: ipc transport requires `transport-ipc` feature"
        );
    }
}

#[tokio::test]
async fn builder_resolves_listener_endpoint_and_service() {
    let server = Server::builder()
        .with_listener(BrokenPipeListener)
        .with_service(StubHandler)
        .build()
        .await
        .unwrap();

    assert_eq!(server.endpoint(), Some("inproc://broken"));
    server.serve().await.unwrap();
}

#[tokio::test]
async fn builder_supports_io_builders_and_endpoint_shortcuts() {
    let (stream, _peer) = tokio::io::duplex(64);
    let server = Server::builder()
        .with_service(StubHandler)
        .with_stream(stream)
        .build()
        .await
        .unwrap();
    assert_eq!(server.endpoint(), None);

    let server = Server::builder()
        .with_service(StubHandler)
        .build_on("inproc://runtime-shortcut")
        .await
        .unwrap();
    assert_eq!(server.endpoint(), Some("inproc://runtime-shortcut"));

    #[cfg(all(feature = "transport-ipc", unix))]
    {
        let ipc = TempIpcPath::new("runtime-shortcut");
        let endpoint = ipc.endpoint();
        let server = Server::builder()
            .with_service(StubHandler)
            .build_on(&endpoint)
            .await
            .unwrap();
        assert_eq!(server.endpoint(), Some(endpoint.as_str()));
    }

    #[cfg(not(all(feature = "transport-ipc", unix)))]
    {
        let err = match Server::builder()
            .with_service(StubHandler)
            .build_on("ipc://unsupported")
            .await
        {
            Ok(_) => panic!("expected unsupported transport"),
            Err(err) => err,
        };
        assert_eq!(
            err.to_string(),
            "io error: ipc transport requires `transport-ipc` feature"
        );
    }

    let result = Server::builder()
        .with_service(Arc::new(StubHandler))
        .with_listener(BrokenPipeListener)
        .serve()
        .await;
    assert!(result.is_ok());

    let client_task = Arc::new(tokio::sync::Mutex::new(None));
    let err = Server::builder()
        .with_service(StubHandler)
        .with_listener(SingleAcceptListener {
            accepted: tokio::sync::Mutex::new(false),
            client_task: client_task.clone(),
        })
        .serve()
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "io error: accept failed");
    client_task
        .lock()
        .await
        .take()
        .expect("client task spawned")
        .await
        .expect("client round-trip must succeed");
}

#[tokio::test]
async fn builder_accepts_max_in_flight_values() {
    // Per-connection limit 0 is clamped to 1 and must not deadlock; both 0 and 1
    // serialize calls even while the global limit is higher.
    for limit in [0, 1] {
        let (entered_tx, mut entered_rx) = mpsc::channel(4);
        let (frames_tx, mut frames_rx) = mpsc::channel(8);
        let release = Arc::new(Semaphore::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let (client_stream, server_stream) = tokio::io::duplex(1024);
        let serve = tokio::spawn({
            let release = Arc::clone(&release);
            let active = Arc::clone(&active);
            async move {
                Server::builder()
                    .with_service(BlockingHandler::new(entered_tx, release, active))
                    .with_stream(CountingReadStream::new(server_stream, frames_tx))
                    .with_max_in_flight(8)
                    .with_max_in_flight_per_connection(limit)
                    .serve()
                    .await
            }
        });
        let client = Arc::new(ConcurrentClient::new(client_stream));
        let first = tokio::spawn({
            let client = Arc::clone(&client);
            async move { client.call::<_, Value>("hold", Value::Null).await }
        });
        tokio::time::timeout(Duration::from_secs(2), frames_rx.recv())
            .await
            .expect("server must read first frame")
            .expect("frame channel open");
        tokio::time::timeout(Duration::from_secs(2), entered_rx.recv())
            .await
            .expect("first call must enter handler")
            .expect("entered channel open");
        assert_eq!(active.load(Ordering::SeqCst), 1);

        let second = tokio::spawn({
            let client = Arc::clone(&client);
            async move { client.call::<_, Value>("hold", Value::Null).await }
        });
        tokio::time::timeout(Duration::from_secs(2), frames_rx.recv())
            .await
            .expect("server must read second frame")
            .expect("frame channel open");
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert!(
            entered_rx.try_recv().is_err(),
            "limit={limit} must hold second call until first releases"
        );
        assert_eq!(active.load(Ordering::SeqCst), 1);

        release.add_permits(1);
        tokio::time::timeout(Duration::from_secs(2), entered_rx.recv())
            .await
            .expect("second call must enter after first releases")
            .expect("entered channel open");
        release.add_permits(1);

        assert_eq!(first.await.unwrap().unwrap(), Value::Null);
        assert_eq!(second.await.unwrap().unwrap(), Value::Null);
        drop(client);
        serve.await.unwrap().unwrap();
    }

    // At per-connection limit = 2, two calls enter concurrently before either releases.
    let (entered_tx, mut entered_rx) = mpsc::channel(4);
    let release = Arc::new(Semaphore::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let (client_stream, server_stream) = tokio::io::duplex(1024);
    let serve = tokio::spawn({
        let release = Arc::clone(&release);
        let active = Arc::clone(&active);
        async move {
            Server::builder()
                .with_service(BlockingHandler::new(entered_tx, release, active))
                .with_stream(server_stream)
                .with_max_in_flight(8)
                .with_max_in_flight_per_connection(2)
                .serve()
                .await
        }
    });
    let client = Arc::new(ConcurrentClient::new(client_stream));
    let first = tokio::spawn({
        let client = Arc::clone(&client);
        async move { client.call::<_, Value>("hold", Value::Null).await }
    });
    let second = tokio::spawn({
        let client = Arc::clone(&client);
        async move { client.call::<_, Value>("hold", Value::Null).await }
    });
    for _ in 0..2 {
        tokio::time::timeout(Duration::from_secs(2), entered_rx.recv())
            .await
            .expect("limit=2 must admit both calls concurrently")
            .expect("entered channel open");
    }
    assert_eq!(active.load(Ordering::SeqCst), 2);
    release.add_permits(2);

    assert_eq!(first.await.unwrap().unwrap(), Value::Null);
    assert_eq!(second.await.unwrap().unwrap(), Value::Null);
    drop(client);
    serve.await.unwrap().unwrap();

    // Global limit = 1 blocks a call on connection 2 while connection 1 holds the permit.
    let (entered_tx, mut entered_rx) = mpsc::channel(4);
    let (frames_tx, mut frames_rx) = mpsc::channel(8);
    let release = Arc::new(Semaphore::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let (c1_stream, s1_stream) = tokio::io::duplex(1024);
    let (c2_stream, s2_stream) = tokio::io::duplex(1024);
    let listener = StreamQueueListener::new(vec![
        Box::new(CountingReadStream::new(s1_stream, frames_tx.clone())),
        Box::new(CountingReadStream::new(s2_stream, frames_tx)),
    ]);
    let serve = tokio::spawn({
        let release = Arc::clone(&release);
        let active = Arc::clone(&active);
        async move {
            Server::builder()
                .with_service(BlockingHandler::new(entered_tx, release, active))
                .with_listener(listener)
                .with_max_in_flight(1)
                .with_max_in_flight_per_connection(4)
                .serve()
                .await
        }
    });
    let c1 = Arc::new(ConcurrentClient::new(c1_stream));
    let c2 = Arc::new(ConcurrentClient::new(c2_stream));
    let call1 = tokio::spawn({
        let c1 = Arc::clone(&c1);
        async move { c1.call::<_, Value>("hold", Value::Null).await }
    });
    tokio::time::timeout(Duration::from_secs(2), frames_rx.recv())
        .await
        .expect("server must read conn1 frame")
        .expect("frame channel open");
    tokio::time::timeout(Duration::from_secs(2), entered_rx.recv())
        .await
        .expect("conn1 call must enter handler")
        .expect("entered channel open");

    let call2 = tokio::spawn({
        let c2 = Arc::clone(&c2);
        async move { c2.call::<_, Value>("hold", Value::Null).await }
    });
    tokio::time::timeout(Duration::from_secs(2), frames_rx.recv())
        .await
        .expect("server must read conn2 frame")
        .expect("frame channel open");
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert!(
        entered_rx.try_recv().is_err(),
        "global limit=1 must hold conn2 call until conn1 releases"
    );
    assert_eq!(active.load(Ordering::SeqCst), 1);

    release.add_permits(1);
    tokio::time::timeout(Duration::from_secs(2), entered_rx.recv())
        .await
        .expect("conn2 call must enter after conn1 releases")
        .expect("entered channel open");
    release.add_permits(1);

    assert_eq!(call1.await.unwrap().unwrap(), Value::Null);
    assert_eq!(call2.await.unwrap().unwrap(), Value::Null);
    drop(c1);
    drop(c2);
    serve.await.unwrap().unwrap();
}

#[tokio::test]
async fn serve_completes_request_round_trip_over_accepted_stream() {
    let client_task = Arc::new(tokio::sync::Mutex::new(None));
    let server = Server::builder()
        .with_service(StubHandler)
        .with_listener(SingleAcceptListener {
            accepted: tokio::sync::Mutex::new(false),
            client_task: client_task.clone(),
        })
        .build()
        .await
        .unwrap();
    let err = server.serve().await.unwrap_err();
    assert_eq!(err.to_string(), "io error: accept failed");
    client_task
        .lock()
        .await
        .take()
        .expect("client task spawned")
        .await
        .expect("client round-trip must succeed");
}

#[tokio::test]
async fn serve_reports_session_read_failures() {
    let attempted = Arc::new(Notify::new());
    let errors = Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = errors.clone();
    let server = Server::builder()
        .with_service(StubHandler)
        .with_session_error_handler(move |error| {
            captured.lock().unwrap().push(error.to_string());
        })
        .with_listener(ReadErrorListener {
            attempted,
            accepted: tokio::sync::Mutex::new(false),
        })
        .build()
        .await
        .unwrap();
    let err = server.serve().await.unwrap_err();
    assert_eq!(err.to_string(), "io error: accept failed");
    assert_eq!(
        errors.lock().unwrap().as_slice(),
        &["io error: read failed"]
    );
}

#[cfg(feature = "transport-websocket")]
#[tokio::test]
async fn build_websocket_zero_exposes_resolved_endpoint() {
    let server = Server::builder()
        .with_service(StubHandler)
        .build_on("ws://127.0.0.1:0/rpc")
        .await
        .unwrap();
    let endpoint = server.endpoint().expect("ws endpoint");
    assert!(endpoint.starts_with("ws://127.0.0.1:"));
    assert!(endpoint.ends_with("/rpc"));
    assert_ne!(endpoint, "ws://127.0.0.1:0/rpc");
}
