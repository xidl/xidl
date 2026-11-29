use super::*;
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
    let listener = WebSocketListener {
        rx: Mutex::new(rx),
        frame_kind: Arc::new(AtomicU8::new(0)),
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
