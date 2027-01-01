use super::super::ConcurrentClient;
use crate::Error;
use serde_json::{Value, json};
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf, duplex,
};

/// Transport whose writes always park forever while tracking reader polls and
/// waker registrations so tests can prove `read_task` is aborted on write timeout.
struct StalledWriteStream {
    read_polls: Arc<AtomicUsize>,
    read_waker: Arc<Mutex<Option<Waker>>>,
}

impl AsyncRead for StalledWriteStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        _buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.read_polls.fetch_add(1, Ordering::SeqCst);
        *self.read_waker.lock().unwrap() = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl AsyncWrite for StalledWriteStream {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        _buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Poll::Pending
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Pending
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[tokio::test(start_paused = true)]
async fn concurrent_client_times_out_stalled_write_and_closes_client() {
    let read_polls = Arc::new(AtomicUsize::new(0));
    let read_waker = Arc::new(Mutex::new(None));
    let stream = StalledWriteStream {
        read_polls: Arc::clone(&read_polls),
        read_waker: Arc::clone(&read_waker),
    };
    let client = Arc::new(ConcurrentClient::with_timeout(
        stream,
        Duration::from_millis(100),
    ));

    let call = tokio::spawn({
        let client = Arc::clone(&client);
        async move { client.call::<_, Value>("slow_write", json!({})).await }
    });

    tokio::time::advance(Duration::from_millis(120)).await;
    let err = call
        .await
        .unwrap()
        .expect_err("stalled write must hit request timeout");
    assert!(matches!(err, Error::RequestTimeout));
    assert!(err.is_timeout());
    assert!(client.is_closed());

    // Verify `read_task` was actually aborted (waking its captured waker must
    // not cause another `poll_read` while `client` is still alive).
    tokio::task::yield_now().await;
    let polls_after_timeout = read_polls.load(Ordering::SeqCst);
    assert!(
        polls_after_timeout >= 1,
        "read_task must have polled before write timeout"
    );
    if let Some(waker) = read_waker.lock().unwrap().take() {
        waker.wake();
    }
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        read_polls.load(Ordering::SeqCst),
        polls_after_timeout,
        "read_task must be aborted on stalled-write timeout and stop polling"
    );

    assert!(matches!(
        client.call::<_, Value>("after_timeout", json!({})).await,
        Err(Error::Protocol("rpc client closed"))
    ));
}

#[tokio::test(start_paused = true)]
async fn concurrent_client_call_with_timeout_overrides_default_deadline() {
    let (client_side, server_side) = duplex(1024);
    let (server_read, mut server_write) = tokio::io::split(server_side);
    let (first_seen_tx, first_seen_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut reader = BufReader::new(server_read);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        let _ = first_seen_tx.send(());

        // Second request receives a normal reply.
        line.clear();
        reader.read_line(&mut line).await.unwrap();
        let req: Value = serde_json::from_str(line.trim()).unwrap();
        let reply = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":\"ok\"}}\n",
            req["id"]
        );
        server_write.write_all(reply.as_bytes()).await.unwrap();
        server_write.flush().await.unwrap();
    });

    // Default client timeout is 30s, but per-call timeout is 50ms.
    let client = Arc::new(ConcurrentClient::new(client_side));
    let first = tokio::spawn({
        let client = Arc::clone(&client);
        async move {
            client
                .call_with_timeout::<_, Value>("slow", json!({}), Duration::from_millis(50))
                .await
        }
    });

    first_seen_rx.await.expect("first call must reach server");
    tokio::time::advance(Duration::from_millis(60)).await;
    let err = first
        .await
        .unwrap()
        .expect_err("per-call timeout must fire at 50ms");
    assert!(matches!(err, Error::RequestTimeout));
    assert!(!client.is_closed());

    // Subsequent call on the same client still succeeds.
    let reply: String = client
        .call_with_timeout("fast", json!({}), Duration::from_secs(2))
        .await
        .expect("subsequent call must succeed");
    assert_eq!(reply, "ok");
    server.await.unwrap();
}

#[tokio::test]
async fn concurrent_client_close_fails_in_flight_calls_and_shuts_down_writer() {
    let (client_side, server_side) = duplex(1024);
    let (mut server_read, _server_write) = tokio::io::split(server_side);
    let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut reader = BufReader::new(&mut server_read);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        let _ = seen_tx.send(());
        let mut trailing = Vec::new();
        let read = reader.read_to_end(&mut trailing).await.unwrap();
        assert_eq!(read, 0, "server must observe EOF after client.close()");
    });

    let client = Arc::new(ConcurrentClient::new(client_side));
    let pending = tokio::spawn({
        let client = Arc::clone(&client);
        async move { client.call::<_, Value>("hold", json!({})).await }
    });

    seen_rx.await.expect("request must reach server");
    client.close().await.expect("close must succeed");
    // Second close is idempotent.
    client
        .close()
        .await
        .expect("second close must be idempotent");
    assert!(client.is_closed());

    let err = tokio::time::timeout(Duration::from_secs(2), pending)
        .await
        .expect("pending call must fail immediately on close")
        .unwrap()
        .expect_err("pending call must fail");
    assert!(matches!(err, Error::Protocol("rpc client closed")));

    assert!(matches!(
        client.call::<_, Value>("after", json!({})).await,
        Err(Error::Protocol("rpc client closed"))
    ));
    tokio::time::timeout(Duration::from_secs(2), server)
        .await
        .expect("server must observe writer shutdown EOF")
        .unwrap();
}
