use super::*;
use crate::transport::test_certs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn tls_round_trip_exchanges_data_over_encrypted_stream() {
    let certs = test_certs::generate();
    let bind_url = format!(
        "tls://127.0.0.1:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = TlsListener::bind(&bind_url).await.expect("tls bind");
    let endpoint = listener.endpoint().expect("resolved tls endpoint");

    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.expect("tls accept");
        let mut buf = [0_u8; 4];
        stream.read_exact(&mut buf).await.expect("server read");
        stream.write_all(&buf).await.expect("server write");
        stream.flush().await.expect("server flush");
    });

    let connect_url = format!("{endpoint}?ca={}&server_name=localhost", certs.ca_path());
    let mut client = connect_tls(&connect_url).await.expect("tls connect");
    client.write_all(b"ping").await.expect("client write");
    client.flush().await.expect("client flush");

    let mut echo = [0_u8; 4];
    client.read_exact(&mut echo).await.expect("client read");
    assert_eq!(&echo, b"ping");

    client.shutdown().await.expect("client shutdown");
    server_task.await.expect("server task");
}

#[tokio::test]
async fn tls_bind_and_connect_validate_required_parameters_before_io() {
    let bind_err = TlsListener::bind("tls://127.0.0.1:0")
        .await
        .err()
        .expect("missing cert/key");
    assert!(
        bind_err
            .to_string()
            .contains("missing tls parameter `cert`")
    );

    let connect_err = connect_tls("tls://127.0.0.1:1")
        .await
        .err()
        .expect("missing ca");
    assert!(
        connect_err
            .to_string()
            .contains("missing tls parameter `ca`")
    );
}

#[tokio::test]
async fn tls_connect_validates_server_name_and_acceptor_inputs() {
    let certs = test_certs::generate();
    let err = connect_tls(&format!(
        "tls://127.0.0.1:1?ca={}&server_name=bad name",
        certs.ca_path()
    ))
    .await
    .err()
    .expect("invalid server name");
    assert_eq!(err.kind(), std::io::ErrorKind::Other);
    assert!(
        err.to_string().to_lowercase().contains("dns"),
        "unexpected error: {err}"
    );

    let missing = std::env::temp_dir().join(format!("xidl-missing-tls-{}", std::process::id()));
    let err = TlsListener::bind(&format!(
        "tls://127.0.0.1:0?cert={}-cert&key={}-key",
        missing.display(),
        missing.display()
    ))
    .await
    .err()
    .expect("invalid cert path");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[tokio::test]
async fn tls_listener_resolves_ephemeral_port_in_endpoint() {
    let certs = test_certs::generate();
    let bind_url = format!(
        "tls://127.0.0.1:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = TlsListener::bind(&bind_url).await.expect("tls bind :0");
    let endpoint = listener.endpoint().expect("resolved tls endpoint");
    assert!(endpoint.starts_with("tls://127.0.0.1:"));
    assert_ne!(endpoint, "tls://127.0.0.1:0");
    assert!(!endpoint.contains("key="));
}

#[tokio::test]
async fn tls_listener_does_not_block_valid_clients_behind_stalled_handshake() {
    let certs = test_certs::generate();
    let bind_url = format!(
        "tls://127.0.0.1:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = TlsListener::bind(&bind_url).await.expect("tls bind :0");
    let endpoint = listener.endpoint().expect("resolved tls endpoint");
    let addr = endpoint
        .strip_prefix("tls://")
        .expect("tls endpoint prefix")
        .to_string();

    let _stalled = tokio::net::TcpStream::connect(&addr)
        .await
        .expect("connect stalled raw tcp");

    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.expect("tls accept");
        let mut buf = [0_u8; 4];
        stream.read_exact(&mut buf).await.expect("server read");
        stream.write_all(&buf).await.expect("server write");
        stream.flush().await.expect("server flush");
    });

    let connect_url = format!("{endpoint}?ca={}&server_name=localhost", certs.ca_path());
    let mut client = tokio::time::timeout(Duration::from_secs(5), connect_tls(&connect_url))
        .await
        .expect("valid tls client must not block behind stalled handshake")
        .expect("tls connect");
    client.write_all(b"ping").await.expect("client write");
    client.flush().await.expect("client flush");

    let mut echo = [0_u8; 4];
    client.read_exact(&mut echo).await.expect("client read");
    assert_eq!(&echo, b"ping");
    client.shutdown().await.expect("client shutdown");
    server_task.await.expect("server task");
}

#[tokio::test]
async fn dropping_tls_listener_aborts_accept_task() {
    struct StopSignal(Arc<AtomicBool>);
    impl Drop for StopSignal {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    let stopped = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel(4);
    let signal = StopSignal(stopped.clone());
    let task = tokio::spawn(async move {
        let _signal = signal;
        std::future::pending::<()>().await;
    });
    let listener = TlsListener {
        endpoint: "tls://127.0.0.1:0".to_string(),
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
    .expect("tls listener drop must abort the accept task");
    drop(tx);
}
