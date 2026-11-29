use super::*;
use crate::transport::test_certs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct StopSignal(Arc<AtomicBool>);

impl Drop for StopSignal {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[tokio::test]
async fn dropping_listener_aborts_accept_task() {
    let stopped = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::unbounded_channel();
    let signal = StopSignal(stopped.clone());
    let task = tokio::spawn(async move {
        let _signal = signal;
        std::future::pending::<()>().await;
    });
    let listener = QuicListener {
        rx: Mutex::new(rx),
        _accept_task: task,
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
async fn closed_cached_connection_is_evicted_without_deadlock() {
    let certs = test_certs::generate();
    let probe = std::net::UdpSocket::bind("127.0.0.1:0").expect("probe udp port");
    let port = probe.local_addr().expect("probe address").port();
    drop(probe);

    let bind_endpoint = format!(
        "quic://127.0.0.1:{port}?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = QuicListener::bind(&bind_endpoint).expect("bind quic listener");
    let connect_endpoint = format!(
        "quic://127.0.0.1:{port}?ca={}&server_name=localhost",
        certs.ca_path()
    );

    let first = connect_quic(&connect_endpoint)
        .await
        .expect("first quic connect");
    drop(first);

    let cached = CONNECTIONS
        .get(&connect_endpoint)
        .map(|entry| Arc::clone(entry.value()))
        .expect("connection must be cached after connect");
    {
        let connection = cached.connection.lock().await;
        connection.handle().close(0_u32.into());
    }

    let second = tokio::time::timeout(Duration::from_secs(10), connect_quic(&connect_endpoint))
        .await
        .expect("eviction must not deadlock")
        .expect("second quic connect");
    drop(second);
    assert!(CONNECTIONS.contains_key(&connect_endpoint));

    CONNECTIONS.remove(&connect_endpoint);
    drop(listener);
}
