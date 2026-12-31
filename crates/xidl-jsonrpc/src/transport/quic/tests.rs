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

struct QuicCacheGuard(String);

impl Drop for QuicCacheGuard {
    fn drop(&mut self) {
        CONNECTIONS.remove(&self.0);
        CONNECT_LOCKS.remove(&self.0);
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
    let listener = QuicListener {
        endpoint: "quic://127.0.0.1:0".to_string(),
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
async fn quic_listener_resolves_ephemeral_port_in_endpoint() {
    let certs = test_certs::generate();
    let bind_endpoint = format!(
        "quic://127.0.0.1:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = QuicListener::bind(&bind_endpoint).expect("bind ephemeral quic listener");
    let endpoint = listener.endpoint().expect("resolved quic endpoint");
    assert!(endpoint.starts_with("quic://127.0.0.1:"));
    assert_ne!(endpoint, "quic://127.0.0.1:0");
    assert!(!endpoint.contains("key="));
}

#[tokio::test]
async fn closed_cached_connection_is_evicted_without_deadlock() {
    let certs = test_certs::generate();
    let bind_endpoint = format!(
        "quic://127.0.0.1:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = QuicListener::bind(&bind_endpoint).expect("bind quic listener");
    let endpoint = listener.endpoint().expect("resolved quic endpoint");
    let connect_endpoint = format!("{endpoint}?ca={}&server_name=localhost", certs.ca_path());
    let _cache_guard = QuicCacheGuard(connect_endpoint.clone());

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

    let replaced = CONNECTIONS
        .get(&connect_endpoint)
        .map(|entry| Arc::clone(entry.value()))
        .expect("reconnected connection must be cached");
    assert!(!Arc::ptr_eq(&cached, &replaced));
    assert!(
        !CONNECT_LOCKS.contains_key(&connect_endpoint),
        "idle connect lock must be cleaned up"
    );

    drop(listener);
}

#[test]
fn quic_config_defaults_server_name_to_url_host_without_ipv6_brackets() {
    let cfg = QuicConfig::parse("quic://api.example.com:4433").expect("parse");
    assert_eq!(cfg.server_name(), "api.example.com");

    let ipv6 = QuicConfig::parse("quic://[::1]:4433").expect("parse ipv6");
    assert_eq!(ipv6.server_name(), "::1");
    assert_eq!(ipv6.addr().expect("addr"), "[::1]:4433");
}

#[tokio::test]
async fn quic_connect_resolves_localhost_hostname() {
    let certs = test_certs::generate();
    let bind_endpoint = format!(
        "quic://localhost:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = QuicListener::bind(&bind_endpoint).expect("bind quic listener");
    let endpoint = listener.endpoint().expect("resolved endpoint");
    let connect_endpoint = format!("{endpoint}?ca={}", certs.ca_path());
    let _cache_guard = QuicCacheGuard(connect_endpoint.clone());

    let stream = connect_quic(&connect_endpoint)
        .await
        .expect("hostname quic connect must succeed");
    drop(stream);
    drop(listener);
}
