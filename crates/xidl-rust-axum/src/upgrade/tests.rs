use super::Upgrade;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, oneshot};

#[test]
fn on_upgrade_returns_bad_request_without_upgrade_extension() {
    let request = Request::new(Body::empty());
    let response = Upgrade::new(request, "xidl-raw".to_string()).on_upgrade(|_| async {});
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn on_upgrade_completes_handshake_and_handles_failed_upgrades() {
    let (fail_status_tx, fail_status_rx) = oneshot::channel();
    let fail_status_tx = Arc::new(Mutex::new(Some(fail_status_tx)));
    let (fail_cb_tx, fail_cb_rx) = oneshot::channel();
    let fail_cb_tx = Arc::new(Mutex::new(Some(fail_cb_tx)));

    let app = Router::new()
        .route(
            "/ok",
            get(|req: Request<Body>| async move {
                Upgrade::new(req, "xidl-raw".to_string()).on_upgrade(|mut io| async move {
                    let mut buf = [0u8; 4];
                    if io.read_exact(&mut buf).await.is_ok() && &buf == b"ping" {
                        let _ = io.write_all(b"pong").await;
                        let _ = io.flush().await;
                    }
                })
            }),
        )
        .route(
            "/fail",
            get(move |req: Request<Body>| {
                let status_slot = Arc::clone(&fail_status_tx);
                let cb_slot = Arc::clone(&fail_cb_tx);
                async move {
                    let cb_tx = cb_slot.lock().await.take().expect("single /fail request");
                    let response = Upgrade::new(req, "xidl-fail".to_string()).on_upgrade(
                        move |_| async move {
                            let _ = cb_tx.send(());
                        },
                    );
                    if let Some(tx) = status_slot.lock().await.take() {
                        let _ = tx.send(response.status());
                    }
                    // Returning a non-101 response causes hyper to resolve the
                    // pending `OnUpgrade` future with an error deterministically.
                    StatusCode::FORBIDDEN
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    tokio::time::timeout(Duration::from_secs(5), async {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(
                b"GET /ok HTTP/1.1\r\nHost: localhost\r\nConnection: upgrade\r\nUpgrade: xidl-raw\r\n\r\n",
            )
            .await
            .unwrap();
        let mut header_buf = Vec::new();
        let mut byte = [0u8; 1];
        while !header_buf.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).await.unwrap();
            header_buf.push(byte[0]);
        }
        let header_text = String::from_utf8(header_buf).unwrap();
        let lower = header_text.to_ascii_lowercase();
        assert!(header_text.starts_with("HTTP/1.1 101 "));
        assert!(lower.contains("upgrade: xidl-raw"));
        assert!(lower.contains("connection: upgrade"));

        stream.write_all(b"ping").await.unwrap();
        let mut reply = [0u8; 4];
        stream.read_exact(&mut reply).await.unwrap();
        assert_eq!(&reply, b"pong");
    })
    .await
    .expect("upgrade handshake round-trip timed out");

    // Send an upgrade request whose server response is non-101 so hyper resolves
    // `OnUpgrade` with an error deterministically without sleeping.
    let mut rejected = TcpStream::connect(addr).await.unwrap();
    rejected
        .write_all(
            b"GET /fail HTTP/1.1\r\nHost: localhost\r\nConnection: upgrade\r\nUpgrade: xidl-fail\r\n\r\n",
        )
        .await
        .unwrap();
    let fail_status = tokio::time::timeout(Duration::from_secs(5), fail_status_rx)
        .await
        .expect("/fail handler timed out")
        .expect("/fail handler dropped status sender");
    assert_eq!(fail_status, StatusCode::SWITCHING_PROTOCOLS);

    let mut status_buf = [0u8; 12];
    tokio::time::timeout(Duration::from_secs(5), rejected.read_exact(&mut status_buf))
        .await
        .expect("reading 403 status timed out")
        .unwrap();
    assert_eq!(&status_buf, b"HTTP/1.1 403");
    // Corrupt the keep-alive connection so hyper errors out and cancels `Pending`.
    rejected.write_all(b"INVALID HTTP\r\n\r\n").await.unwrap();
    drop(rejected);

    let cb_outcome = tokio::time::timeout(Duration::from_secs(5), fail_cb_rx)
        .await
        .expect("spawned upgrade task did not terminate");
    assert!(
        cb_outcome.is_err(),
        "upgrade callback must not run when upgrade fails"
    );

    server.abort();
    let _ = server.await;
}
