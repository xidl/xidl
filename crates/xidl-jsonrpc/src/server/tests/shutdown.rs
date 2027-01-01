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
        crate::transport::PeerInfo,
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
                Ok((stream, crate::transport::PeerInfo::Other))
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

#[tokio::test(start_paused = true)]
async fn serve_with_shutdown_returns_promptly_with_idle_concurrent_client() {
    let endpoint = format!("inproc://shutdown-idle-{}", std::process::id());
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = Server::builder()
        .with_service(StubHandler)
        .with_shutdown_grace_period(Duration::from_secs(5))
        .build_on(&endpoint)
        .await
        .unwrap();
    let task = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let client_stream = crate::connect(&endpoint).await.unwrap();
    let client = crate::ConcurrentClient::new(client_stream);
    assert_eq!(
        client.call::<_, Value>("ok", json!(1)).await.unwrap(),
        Value::Null
    );

    // Keep `client` open and idle while triggering shutdown; server must exit
    // promptly without waiting for the 5s grace period.
    let _ = shutdown_tx.send(());
    tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("serve_with_shutdown must return promptly with an idle ConcurrentClient")
        .expect("join server")
        .expect("server exit ok");
    drop(client);
}

#[tokio::test(start_paused = true)]
async fn serve_with_shutdown_stops_active_endless_server_stream_promptly() {
    struct EndlessStreamHandler {
        started: mpsc::Sender<()>,
    }

    #[async_trait::async_trait]
    impl crate::Handler for EndlessStreamHandler {
        async fn handle(&self, _method: &str, _params: Value) -> Result<Value, crate::Error> {
            Ok(Value::Null)
        }

        fn accepts_bidi(&self, method: &str) -> bool {
            method == "events" || method == "stuck"
        }

        async fn handle_bidi(
            &self,
            method: &str,
            _params: Value,
            mut stream: crate::stream::ReaderWriter<Value, Value>,
        ) -> Result<(), crate::Error> {
            let _ = self.started.send(()).await;
            if method == "stuck" {
                std::future::pending::<()>().await;
                return Ok(());
            }
            let mut seq = 0u64;
            loop {
                tokio::select! {
                    _ = stream.wait_shutdown() => break,
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {
                        seq += 1;
                        stream.write(json!({ "seq": seq })).await?;
                    }
                }
            }
            stream.close().await
        }
    }

    // (a) Cooperative endless stream exits well before the 5s grace period.
    let (started_tx, mut started_rx) = mpsc::channel(1);
    let (client_stream, server_stream) = tokio::io::duplex(2048);
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = Server::builder()
        .with_service(EndlessStreamHandler {
            started: started_tx,
        })
        .with_stream(server_stream)
        .with_shutdown_grace_period(Duration::from_secs(5))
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

    let mut reader = crate::stream::open_server_stream_client(client_stream, "events", Value::Null)
        .await
        .unwrap();
    started_rx.recv().await.expect("stream handler started");
    let first = reader
        .read()
        .await
        .expect("first event")
        .expect("valid event");
    assert_eq!(first["seq"], json!(1));

    let _ = shutdown_tx.send(());
    tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("cooperative endless stream must exit promptly on shutdown")
        .expect("join server")
        .expect("server exit ok");

    // (b) Uncooperative endless stream is aborted cleanly once grace period elapses
    // without reporting a spurious panic callback.
    let (started_tx, mut started_rx) = mpsc::channel(1);
    let (client_stream, server_stream) = tokio::io::duplex(2048);
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let errors = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let captured = Arc::clone(&errors);
    let server = Server::builder()
        .with_service(EndlessStreamHandler {
            started: started_tx,
        })
        .with_stream(server_stream)
        .with_shutdown_grace_period(Duration::from_millis(60))
        .with_session_error_handler(move |err| {
            captured.lock().unwrap().push(err.to_string());
        })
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

    let _reader = crate::stream::open_server_stream_client(client_stream, "stuck", Value::Null)
        .await
        .unwrap();
    started_rx.recv().await.expect("stuck handler started");

    let _ = shutdown_tx.send(());
    tokio::time::advance(Duration::from_millis(30)).await;
    assert!(
        !task.is_finished(),
        "stuck endless stream must wait until the grace period elapses before aborting"
    );
    tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("stuck endless stream must be aborted after grace period")
        .expect("join server")
        .expect("server exit ok");
    assert!(
        errors.lock().unwrap().is_empty(),
        "grace-period abort must not emit spurious panic callbacks: {:?}",
        errors.lock().unwrap()
    );
}

#[tokio::test]
async fn serve_recovers_from_transient_not_connected_and_emfile_accept_errors() {
    struct ResilientAcceptListener {
        step: tokio::sync::Mutex<u8>,
        stream:
            tokio::sync::Mutex<Option<Box<dyn crate::transport::Stream + Unpin + Send + 'static>>>,
    }

    #[async_trait::async_trait]
    impl crate::transport::Listener for ResilientAcceptListener {
        async fn accept(
            &self,
        ) -> std::io::Result<(
            Box<dyn crate::transport::Stream + Unpin + Send + 'static>,
            crate::transport::PeerInfo,
        )> {
            let mut step = self.step.lock().await;
            match *step {
                0 => {
                    *step = 1;
                    Err(std::io::Error::new(
                        std::io::ErrorKind::NotConnected,
                        "peer disconnected before accept",
                    ))
                }
                1 => {
                    *step = 2;
                    #[cfg(unix)]
                    let err = std::io::Error::from_raw_os_error(24);
                    #[cfg(windows)]
                    let err = std::io::Error::from_raw_os_error(10024);
                    #[cfg(not(any(unix, windows)))]
                    let err = std::io::Error::new(std::io::ErrorKind::Interrupted, "retry");
                    Err(err)
                }
                2 => {
                    *step = 3;
                    let stream = self.stream.lock().await.take().expect("queued stream");
                    Ok((stream, crate::transport::PeerInfo::Other))
                }
                _ => Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "done")),
            }
        }
    }

    let (client_stream, server_stream) = tokio::io::duplex(1024);
    let listener = ResilientAcceptListener {
        step: tokio::sync::Mutex::new(0),
        stream: tokio::sync::Mutex::new(Some(Box::new(server_stream))),
    };
    let server = Server::builder()
        .with_service(StubHandler)
        .with_listener(listener)
        .build()
        .await
        .unwrap();
    let task = tokio::spawn(async move { server.serve().await });

    let mut client = crate::Client::new(client_stream);
    let reply: Value = tokio::time::timeout(Duration::from_secs(2), client.call("ok", json!(1)))
        .await
        .expect("server must survive NotConnected and EMFILE accept errors")
        .unwrap();
    assert_eq!(reply, Value::Null);
    drop(client);
    task.await.unwrap().unwrap();
}
