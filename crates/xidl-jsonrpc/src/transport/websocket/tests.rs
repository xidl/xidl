use super::*;
use crate::TransportOptions;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct StopSignal(Arc<AtomicBool>);

impl Drop for StopSignal {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[tokio::test]
async fn dropping_listener_aborts_accept_task() {
    let stopped = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel(4);
    let signal = StopSignal(stopped.clone());
    let task = tokio::spawn(async move {
        let _signal = signal;
        std::future::pending::<()>().await;
    });
    let listener = WebSocketListener {
        endpoint: "ws://127.0.0.1:0".to_string(),
        rx: Mutex::new(rx),
        accept_task: task,
    };

    drop(listener);

    tokio::time::timeout(Duration::from_secs(1), async {
        while !stopped.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("listener drop must abort the accept task");
    drop(tx);
}

#[tokio::test]
async fn websocket_listener_resolves_ephemeral_port_in_endpoint() {
    let listener = WebSocketListener::bind("ws://127.0.0.1:0/rpc")
        .await
        .expect("bind ephemeral ws listener");
    let endpoint = listener.endpoint().expect("resolved endpoint");
    assert!(endpoint.starts_with("ws://127.0.0.1:"));
    assert!(endpoint.ends_with("/rpc"));
    assert_ne!(endpoint, "ws://127.0.0.1:0/rpc");
}

#[tokio::test]
async fn websocket_binary_mode_preserves_raw_bytes_without_newline_injection() {
    let listener =
        WebSocketListener::bind_with_frame_kind("ws://127.0.0.1:0/bin", FrameKind::Binary)
            .await
            .expect("bind binary ws listener");
    let endpoint = listener.endpoint().expect("resolved endpoint");

    let payload = [0x00_u8, 0x00, 0x00, 0x02, 0xc1, 0xff];
    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.expect("accept ws");
        let mut received = [0_u8; 6];
        stream
            .read_exact(&mut received)
            .await
            .expect("read exact binary payload");
        assert_eq!(received, payload);
        stream.write_all(&received).await.expect("write binary");
        stream.flush().await.expect("flush binary");
        // Verify no extra trailing delimiter (like `\n`) was injected after the payload.
        let mut extra = Vec::new();
        stream.read_to_end(&mut extra).await.expect("read eof");
        assert!(extra.is_empty(), "unexpected trailing bytes: {extra:?}");
    });

    let mut client = TransportOptions::new()
        .with_frame_kind(FrameKind::Binary)
        .connect_websocket(&endpoint)
        .await
        .expect("connect binary ws");
    client.write_all(&payload).await.expect("client write");
    client.flush().await.expect("client flush");
    let mut echoed = [0_u8; 6];
    client
        .read_exact(&mut echoed)
        .await
        .expect("read echoed binary");
    assert_eq!(echoed, payload);
    client.shutdown().await.expect("client shutdown");
    server_task.await.expect("server task");
}

#[tokio::test]
async fn websocket_rejects_mismatched_frame_kinds() {
    let listener = WebSocketListener::bind_with_frame_kind("ws://127.0.0.1:0", FrameKind::Binary)
        .await
        .expect("bind binary ws listener");
    let endpoint = listener.endpoint().expect("resolved endpoint");

    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.expect("accept ws");
        let mut buf = [0_u8; 8];
        let err = stream
            .read(&mut buf)
            .await
            .expect_err("binary listener must reject text frame");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("websocket binary framing"));
    });

    let mut client = connect_websocket(&endpoint).await.expect("connect text ws");
    client.write_all(b"hello\n").await.expect("write text");
    client.flush().await.expect("flush text");
    server_task.await.expect("server task");

    let listener = WebSocketListener::bind("ws://127.0.0.1:0")
        .await
        .expect("bind text ws listener");
    let endpoint = listener.endpoint().expect("resolved endpoint");

    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.expect("accept ws");
        let mut buf = [0_u8; 8];
        let err = stream
            .read(&mut buf)
            .await
            .expect_err("text listener must reject binary frame");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("websocket text framing"));
    });

    let mut client = TransportOptions::new()
        .with_frame_kind(FrameKind::Binary)
        .connect(&endpoint)
        .await
        .expect("connect binary ws");
    client.write_all(&[0x01, 0x02]).await.expect("write binary");
    client.flush().await.expect("flush binary");
    server_task.await.expect("server task");
}

#[tokio::test]
async fn websocket_text_mode_rejects_non_utf8_outgoing_payload() {
    let listener = WebSocketListener::bind("ws://127.0.0.1:0")
        .await
        .expect("bind text ws listener");
    let endpoint = listener.endpoint().expect("resolved endpoint");
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let server_task = tokio::spawn(async move {
        let (_stream, _peer) = listener.accept().await.expect("accept ws");
        let _ = done_rx.await;
    });

    let mut client = connect_websocket(&endpoint).await.expect("connect text ws");
    client
        .write_all(&[0xff, 0xfe])
        .await
        .expect("buffer non-utf8");
    let err = client
        .flush()
        .await
        .expect_err("text mode flush must reject non-utf8 bytes");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert!(err.to_string().contains("non-utf8"));
    let _ = done_tx.send(());
    server_task.await.expect("server task");
}

#[tokio::test]
#[allow(clippy::result_large_err)]
async fn websocket_connector_does_not_leak_ca_query_param_in_http_request() {
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = tcp.local_addr().unwrap();
    let captured_uri = Arc::new(std::sync::Mutex::new(String::new()));
    let captured_clone = captured_uri.clone();
    let server = tokio::spawn(async move {
        let (stream, _) = tcp.accept().await.unwrap();
        let callback =
            move |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                  resp: tokio_tungstenite::tungstenite::handshake::server::Response| {
                *captured_clone.lock().unwrap() = req.uri().to_string();
                Ok(resp)
            };
        let _ws = tokio_tungstenite::accept_hdr_async(stream, callback)
            .await
            .unwrap();
    });

    let url = format!("ws://{addr}/rpc?ca=/secret/local/ca.pem&app=demo");
    let _client = connect_websocket(&url).await.unwrap();
    server.await.unwrap();
    let uri = captured_uri.lock().unwrap().clone();
    assert_eq!(uri, "/rpc?app=demo");
    assert!(!uri.contains("ca="));
}

#[tokio::test]
async fn websocket_large_message_reads_incrementally_across_small_buffers() {
    let listener = WebSocketListener::bind("ws://127.0.0.1:0").await.unwrap();
    let endpoint = listener.endpoint().unwrap();
    let payload = format!("{}\n", "a".repeat(32 * 1024));
    let expected = payload.clone();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        stream.write_all(payload.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        stream.shutdown().await.unwrap();
    });

    let mut client = connect_websocket(&endpoint).await.unwrap();
    let mut collected = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let n = client.read(&mut chunk).await.unwrap();
        if n == 0 {
            break;
        }
        collected.extend_from_slice(&chunk[..n]);
    }
    assert_eq!(collected, expected.as_bytes());
    server.await.unwrap();
}
