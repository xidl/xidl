use super::*;

struct RegistryGuard(&'static str);

impl Drop for RegistryGuard {
    fn drop(&mut self) {
        REGISTRY.remove(self.0);
    }
}

#[tokio::test]
async fn connect_inproc_recovers_when_bound_channel_is_closed() {
    let endpoint = "inproc-closed-channel";
    let _guard = RegistryGuard(endpoint);
    let listener = InprocListener::bind(endpoint).expect("bind");
    listener.rx.lock().await.close();

    let _client = connect_inproc(endpoint).expect("connect");

    let state = REGISTRY.get(endpoint).expect("registry").clone();
    let entry = state.lock().expect("lock");
    assert!(entry.bound.is_none());
    assert_eq!(entry.pending.len(), 1);
}

#[tokio::test]
async fn inproc_accept_returns_broken_pipe_after_channel_close() {
    let endpoint = "inproc-accept-closed";
    let _guard = RegistryGuard(endpoint);
    let listener = InprocListener::bind(endpoint).expect("bind");
    listener.rx.lock().await.close();

    let err = listener.accept().await.err().expect("closed channel");
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inproc_drop_and_rebind_never_orphans_listener() {
    let endpoint = "inproc-drop-rebind-race";
    let _guard = RegistryGuard(endpoint);
    for _ in 0..100 {
        let listener = InprocListener::bind(endpoint).expect("bind");
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let drop_barrier = barrier.clone();
        let dropper = std::thread::spawn(move || {
            drop_barrier.wait();
            drop(listener);
        });
        barrier.wait();
        let rebound = loop {
            match InprocListener::bind(endpoint) {
                Ok(listener) => break listener,
                Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                    std::thread::yield_now();
                }
                Err(err) => panic!("unexpected bind error: {err}"),
            }
        };
        dropper.join().expect("join dropper");
        let _client = connect_inproc(endpoint).expect("connect");
        tokio::time::timeout(std::time::Duration::from_secs(1), rebound.accept())
            .await
            .expect("rebound listener must not be orphaned by concurrent drop")
            .expect("accept");
    }
}

#[test]
fn connect_inproc_caps_pending_queue() {
    let endpoint = "inproc-pending-cap";
    let _guard = RegistryGuard(endpoint);
    let mut clients = Vec::with_capacity(MAX_PENDING_CONNECTIONS);
    for _ in 0..MAX_PENDING_CONNECTIONS {
        clients.push(connect_inproc(endpoint).expect("within cap"));
    }
    let err = connect_inproc(endpoint).expect_err("exceeding pending cap must fail");
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
}
