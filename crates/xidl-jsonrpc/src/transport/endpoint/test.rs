use super::Endpoint;

#[test]
fn parse_falls_back_to_tcp_when_scheme_is_missing() {
    match Endpoint::parse("127.0.0.1:7000") {
        Endpoint::Tcp(addr) => assert_eq!(addr, "127.0.0.1:7000"),
        _ => panic!("expected tcp endpoint"),
    }
}

#[test]
fn parse_strips_tcp_scheme_prefix() {
    match Endpoint::parse("tcp://127.0.0.1:7001") {
        Endpoint::Tcp(addr) => assert_eq!(addr, "127.0.0.1:7001"),
        _ => panic!("expected tcp endpoint"),
    }
}

#[test]
fn parse_preserves_quic_tls_and_websocket_schemes() {
    match Endpoint::parse("quic://127.0.0.1:7002") {
        Endpoint::Quic(endpoint) => assert_eq!(endpoint, "quic://127.0.0.1:7002"),
        _ => panic!("expected quic endpoint"),
    }
    match Endpoint::parse("tls://127.0.0.1:7003") {
        Endpoint::Tls(endpoint) => assert_eq!(endpoint, "tls://127.0.0.1:7003"),
        _ => panic!("expected tls endpoint"),
    }
    match Endpoint::parse("wss://127.0.0.1:7004/rpc") {
        Endpoint::WebSocket(endpoint) => assert_eq!(endpoint, "wss://127.0.0.1:7004/rpc"),
        _ => panic!("expected websocket endpoint"),
    }
}

#[cfg(feature = "transport-quic")]
#[tokio::test]
async fn bind_and_connect_quic_cover_feature_enabled_dispatch() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let certs = crate::transport::test_certs::generate();
    let options = crate::TransportOptions::new();
    let bind_url = format!(
        "quic://127.0.0.1:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let (listener, endpoint) = options
        .bind(&bind_url)
        .await
        .expect("quic bind should succeed")
        .into_parts();
    assert!(endpoint.starts_with("quic://127.0.0.1:"));
    assert_ne!(endpoint, "quic://127.0.0.1:0");

    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.expect("accept quic stream");
        let mut buf = [0_u8; 4];
        stream.read_exact(&mut buf).await.expect("read ping");
        assert_eq!(&buf, b"ping");
        stream.write_all(b"pong").await.expect("write pong");
        stream.flush().await.expect("flush pong");
        stream.shutdown().await.expect("shutdown quic server");
        listener
    });

    let connect_url = format!("{endpoint}?ca={}&server_name=localhost", certs.ca_path());
    let mut client = options
        .connect(&connect_url)
        .await
        .expect("quic connect should succeed");
    client.write_all(b"ping").await.expect("write ping");
    client.flush().await.expect("flush ping");
    client.shutdown().await.expect("shutdown quic client");
    let mut reply = [0_u8; 4];
    client.read_exact(&mut reply).await.expect("read pong");
    assert_eq!(&reply, b"pong");
    let _listener = server_task.await.expect("quic server task");
}

#[test]
fn parse_rejects_schemeless_paths_with_ipc_hint() {
    for raw in [
        "/tmp/xidl.sock",
        r"\\.\pipe\xidl",
        r"\pipe\xidl",
        r"C:\temp\xidl.sock",
        "D:/temp/xidl.sock",
    ] {
        match Endpoint::parse(raw) {
            Endpoint::InvalidPath(path) => assert_eq!(path, raw),
            _ => panic!("expected invalid path endpoint for {raw}"),
        }
    }
}

#[tokio::test]
async fn bind_and_connect_reject_schemeless_paths_advising_ipc_scheme() {
    let options = crate::TransportOptions::new();
    for raw in [
        "/tmp/xidl-test.sock",
        r"\\.\pipe\xidl-test",
        r"C:\temp\xidl-test.sock",
    ] {
        let bind_err = options
            .bind(raw)
            .await
            .err()
            .expect("schemeless path bind must fail");
        assert_eq!(bind_err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(
            bind_err.to_string().contains("ipc://"),
            "bind error must advise ipc://, got: {bind_err}"
        );

        let connect_err = options
            .connect(raw)
            .await
            .err()
            .expect("schemeless path connect must fail");
        assert_eq!(connect_err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(
            connect_err.to_string().contains("ipc://"),
            "connect error must advise ipc://, got: {connect_err}"
        );
    }
}

#[test]
fn parse_marks_unknown_schemes_as_unsupported() {
    match Endpoint::parse("foo://bar") {
        Endpoint::Unsupported(endpoint) => assert_eq!(endpoint, "foo://bar"),
        _ => panic!("expected unsupported endpoint"),
    }
}

#[tokio::test]
async fn bind_and_connect_report_unsupported_schemes_as_invalid_input() {
    let options = crate::TransportOptions::new();
    let bind_err = options
        .bind("foo://bar")
        .await
        .err()
        .expect("unsupported bind should fail");
    assert_eq!(bind_err.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(bind_err.to_string(), "unsupported scheme: foo://bar");

    let connect_err = options
        .connect("foo://bar")
        .await
        .err()
        .expect("unsupported connect should fail");
    assert_eq!(connect_err.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(connect_err.to_string(), "unsupported scheme: foo://bar");
}
