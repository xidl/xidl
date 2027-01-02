use crate::{Client, Error, Handler, PeerInfo, Server, connect};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

struct CountingHandler {
    calls: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl Handler for CountingHandler {
    async fn handle(&self, _method: &str, _params: Value) -> Result<Value, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Value::Null)
    }
}

fn assert_transport_rejected(err: &Error) {
    assert!(
        matches!(err, Error::Protocol("no response") | Error::Io(_)) && !err.is_timeout(),
        "rejected peer must fail with transport disconnect/EOF, got: {err:?}"
    );
}

#[tokio::test]
async fn accept_filter_allows_matching_and_rejects_unauthorized_inproc_peers() {
    let allow = Arc::new(AtomicBool::new(false));
    let allow_filter = Arc::clone(&allow);
    let calls = Arc::new(AtomicUsize::new(0));
    let endpoint = format!("inproc://accept-filter-inproc-{}", std::process::id());

    let server = Server::builder()
        .with_service(CountingHandler {
            calls: Arc::clone(&calls),
        })
        .with_accept_filter(move |peer| {
            matches!(peer, PeerInfo::Inproc) && allow_filter.load(Ordering::SeqCst)
        })
        .build_on(&endpoint)
        .await
        .unwrap();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let serve = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let rejected_stream = connect(&endpoint).await.unwrap();
    let mut rejected = Client::new(rejected_stream);
    let err = tokio::time::timeout(
        Duration::from_secs(2),
        rejected.call::<_, Value>("ok", json!(1)),
    )
    .await
    .expect("rejected inproc peer must fail promptly")
    .expect_err("rejected inproc peer must not succeed");
    assert_transport_rejected(&err);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    allow.store(true, Ordering::SeqCst);
    let allowed_stream = connect(&endpoint).await.unwrap();
    let mut allowed = Client::new(allowed_stream);
    let reply: Value = tokio::time::timeout(Duration::from_secs(2), allowed.call("ok", json!(1)))
        .await
        .expect("allowed inproc peer must succeed")
        .unwrap();
    assert_eq!(reply, Value::Null);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    drop(allowed);

    let _ = shutdown_tx.send(());
    tokio::time::timeout(Duration::from_secs(2), serve)
        .await
        .expect("server must shut down")
        .unwrap()
        .unwrap();
}

#[cfg(feature = "transport-tcp")]
#[tokio::test]
async fn accept_filter_allows_matching_and_rejects_unauthorized_tcp_peers() {
    let allow = Arc::new(AtomicBool::new(false));
    let allow_filter = Arc::clone(&allow);
    let saw_tcp_loopback = Arc::new(AtomicBool::new(false));
    let saw_flag = Arc::clone(&saw_tcp_loopback);
    let calls = Arc::new(AtomicUsize::new(0));

    let server = Server::builder()
        .with_service(CountingHandler {
            calls: Arc::clone(&calls),
        })
        .with_accept_filter(move |peer| {
            if let PeerInfo::Tcp(addr) = peer
                && addr.ip().is_loopback()
            {
                saw_flag.store(true, Ordering::SeqCst);
            }
            allow_filter.load(Ordering::SeqCst)
        })
        .build_on("tcp://127.0.0.1:0")
        .await
        .unwrap();
    let endpoint = server.endpoint().expect("tcp endpoint").to_string();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let serve = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    // Disallowed peer is dropped immediately without dispatching to the handler.
    let rejected_stream = connect(&endpoint).await.unwrap();
    let mut rejected = Client::new(rejected_stream);
    let err = tokio::time::timeout(
        Duration::from_secs(2),
        rejected.call::<_, Value>("ok", json!(1)),
    )
    .await
    .expect("rejected TCP peer must fail promptly")
    .expect_err("rejected TCP peer must not succeed");
    assert_transport_rejected(&err);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "rejected peer must never reach handler"
    );
    assert!(
        saw_tcp_loopback.load(Ordering::SeqCst),
        "accept filter must observe PeerInfo::Tcp loopback address"
    );

    // Matching peer succeeds on the same server.
    allow.store(true, Ordering::SeqCst);
    let allowed_stream = connect(&endpoint).await.unwrap();
    let mut allowed = Client::new(allowed_stream);
    let reply: Value = tokio::time::timeout(Duration::from_secs(2), allowed.call("ok", json!(1)))
        .await
        .expect("allowed TCP peer must succeed")
        .unwrap();
    assert_eq!(reply, Value::Null);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    drop(allowed);

    let _ = shutdown_tx.send(());
    tokio::time::timeout(Duration::from_secs(2), serve)
        .await
        .expect("server must shut down")
        .unwrap()
        .unwrap();
}

#[cfg(all(feature = "transport-ipc", unix))]
#[tokio::test]
async fn accept_filter_allows_matching_and_rejects_unauthorized_unix_ipc_peers() {
    use crate::transport::test_ipc::TempIpcPath;
    use std::os::unix::fs::MetadataExt;

    let ipc = TempIpcPath::new("accept-filter");
    let endpoint = ipc.endpoint();
    let socket_path = ipc.path().to_path_buf();
    let allow = Arc::new(AtomicBool::new(false));
    let allow_filter = Arc::clone(&allow);
    let expected_pid = std::process::id() as i32;
    let saw_unix_peer = Arc::new(AtomicBool::new(false));
    let saw_flag = Arc::clone(&saw_unix_peer);
    let calls = Arc::new(AtomicUsize::new(0));

    let server = Server::builder()
        .with_service(CountingHandler {
            calls: Arc::clone(&calls),
        })
        .with_accept_filter(move |peer| {
            let expected_uid = std::fs::metadata(&socket_path)
                .expect("bound socket metadata")
                .uid();
            let matches_self = matches!(
                peer,
                PeerInfo::Unix { uid, pid, .. }
                    if *uid == expected_uid && pid.is_none_or(|p| p == expected_pid)
            );
            if matches_self {
                saw_flag.store(true, Ordering::SeqCst);
            }
            matches_self && allow_filter.load(Ordering::SeqCst)
        })
        .build_on(&endpoint)
        .await
        .unwrap();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let serve = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    // Rejected peer fails promptly and never invokes the handler.
    let rejected_stream = connect(&endpoint).await.unwrap();
    let mut rejected = Client::new(rejected_stream);
    let err = tokio::time::timeout(
        Duration::from_secs(2),
        rejected.call::<_, Value>("ok", json!(1)),
    )
    .await
    .expect("rejected IPC peer must fail promptly")
    .expect_err("rejected IPC peer must not succeed");
    assert_transport_rejected(&err);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "rejected IPC peer must never reach handler"
    );
    assert!(
        saw_unix_peer.load(Ordering::SeqCst),
        "accept filter must observe PeerInfo::Unix matching owner UID and PID"
    );

    // Allowed peer succeeds cleanly.
    allow.store(true, Ordering::SeqCst);
    let allowed_stream = connect(&endpoint).await.unwrap();
    let mut allowed = Client::new(allowed_stream);
    let reply: Value = tokio::time::timeout(Duration::from_secs(2), allowed.call("ok", json!(1)))
        .await
        .expect("allowed IPC peer must succeed")
        .unwrap();
    assert_eq!(reply, Value::Null);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    drop(allowed);

    let _ = shutdown_tx.send(());
    tokio::time::timeout(Duration::from_secs(2), serve)
        .await
        .expect("server must shut down")
        .unwrap()
        .unwrap();
}
