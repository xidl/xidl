mod security;

#[cfg(all(feature = "transport-ipc", unix))]
use super::test_ipc::TempIpcPath;
use crate::transport::{
    BoundListener, InprocListener, IoListener, Listener, PeerInfo, bind, connect, connect_inproc,
};
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};

struct EndpointlessListener;

#[async_trait::async_trait]
impl Listener for EndpointlessListener {
    async fn accept(
        &self,
    ) -> std::io::Result<(
        Box<dyn crate::transport::Stream + Unpin + Send + 'static>,
        PeerInfo,
    )> {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "unused",
        ))
    }
}

#[test]
fn core_helpers_return_expected_values() {
    assert!(super::core::AcceptError::is_transient(
        &std::io::Error::new(
            std::io::ErrorKind::NotConnected,
            "peer disconnected before accept"
        )
    ));
    assert!(!super::core::AcceptError::is_transient(
        &std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied")
    ));
    #[cfg(unix)]
    {
        assert!(super::core::AcceptError::is_resource_exhausted(
            &std::io::Error::from_raw_os_error(24)
        ));
        assert!(super::core::AcceptError::is_resource_exhausted(
            &std::io::Error::from_raw_os_error(23)
        ));
        assert!(!super::core::AcceptError::is_resource_exhausted(
            &std::io::Error::from_raw_os_error(13)
        ));
    }
    assert!(!super::core::AcceptError::is_fd_exhaustion_code(None));
    assert!(!super::core::AcceptError::is_fd_exhaustion_code(Some(1)));
    #[cfg(any(
        not(any(unix, windows)),
        not(feature = "transport-ipc"),
        not(feature = "transport-tcp"),
        not(feature = "transport-quic"),
        not(feature = "transport-tls"),
        not(feature = "transport-websocket")
    ))]
    {
        let err = super::core::unsupported("nope");
        assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
        assert_eq!(err.to_string(), "nope");
    }
}

#[test]
fn bound_listener_keeps_endpoint() {
    let bound = BoundListener::new(Box::new(EndpointlessListener), "inproc://kept".to_string());
    let (_listener, endpoint) = bound.into_parts();
    assert_eq!(endpoint, "inproc://kept");
}

#[tokio::test]
async fn io_listener_accepts_once_and_then_breaks() {
    let (listener_stream, mut peer_stream) = tokio::io::duplex(64);
    let writer_task = tokio::spawn(async move {
        peer_stream.write_all(b"ping").await.unwrap();
        let mut pong = [0_u8; 4];
        peer_stream.read_exact(&mut pong).await.unwrap();
        assert_eq!(&pong, b"pong");
        peer_stream.shutdown().await.unwrap();
    });

    let expected_vectored = listener_stream.is_write_vectored();
    let listener = IoListener::from_stream(listener_stream);
    let (mut stream, peer) = listener.accept().await.unwrap();
    assert_eq!(peer, PeerInfo::Other);
    let mut buf = [0_u8; 4];
    stream.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"ping");
    assert_eq!(stream.is_write_vectored(), expected_vectored);

    let written = stream
        .write_vectored(&[std::io::IoSlice::new(b"po"), std::io::IoSlice::new(b"ng")])
        .await
        .unwrap();
    assert_eq!(written, 4);
    stream.flush().await.unwrap();
    stream.shutdown().await.unwrap();

    let err = match listener.accept().await {
        Ok(_) => panic!("expected broken pipe"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    writer_task.await.unwrap();
}

#[tokio::test]
async fn inproc_listener_supports_pending_and_duplicate_bind_detection() {
    let endpoint = "transport-tests-pending";
    let mut client = connect_inproc(endpoint).unwrap();
    let listener = InprocListener::bind(endpoint).unwrap();
    assert_eq!(
        listener.endpoint().as_deref(),
        Some("inproc://transport-tests-pending")
    );

    let (mut server, _peer) = listener.accept().await.unwrap();
    client.write_all(b"hello").await.unwrap();
    client.shutdown().await.unwrap();
    let mut buf = String::new();
    server.read_to_string(&mut buf).await.unwrap();
    assert_eq!(buf, "hello");

    let err = match InprocListener::bind(endpoint) {
        Ok(_) => panic!("expected duplicate bind error"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
}

#[tokio::test]
async fn endpoint_bind_and_connect_cover_supported_and_unsupported_schemes() {
    let bound = bind("inproc://endpoint-bind").await.unwrap();
    let (_listener, endpoint) = bound.into_parts();
    assert_eq!(endpoint, "inproc://endpoint-bind");

    let mut client = connect("inproc://endpoint-connect").await.unwrap();
    let listener = InprocListener::bind("endpoint-connect").unwrap();
    let (mut server, _peer) = listener.accept().await.unwrap();

    client.write_all(b"hi").await.unwrap();
    client.shutdown().await.unwrap();
    let mut buf = String::new();
    server.read_to_string(&mut buf).await.unwrap();
    assert_eq!(buf, "hi");

    #[cfg(all(feature = "transport-ipc", unix))]
    {
        let ipc = TempIpcPath::new("endpoint-connect");
        let endpoint = ipc.endpoint();
        let bound = bind(&endpoint).await.unwrap();
        let (listener, bound_endpoint) = bound.into_parts();
        assert_eq!(bound_endpoint, endpoint);

        let client_task = tokio::spawn({
            let endpoint = endpoint.clone();
            async move {
                let mut client = connect(&endpoint).await.unwrap();
                client.write_all(b"ipc").await.unwrap();
                client.shutdown().await.unwrap();
            }
        });

        let (mut server, _peer) = listener.accept().await.unwrap();
        let mut buf = String::new();
        server.read_to_string(&mut buf).await.unwrap();
        assert_eq!(buf, "ipc");
        client_task.await.unwrap();
    }

    let unsupported_endpoints: &[&str] = &[
        #[cfg(not(all(feature = "transport-ipc", any(unix, windows))))]
        "ipc://unsupported",
        #[cfg(not(feature = "transport-quic"))]
        "quic://127.0.0.1:9999",
        #[cfg(not(feature = "transport-tls"))]
        "tls://127.0.0.1:9999",
        #[cfg(not(feature = "transport-websocket"))]
        "ws://127.0.0.1:9999",
        #[cfg(not(feature = "transport-tcp"))]
        "127.0.0.1:9999",
    ];
    for endpoint in unsupported_endpoints {
        let err = match bind(endpoint).await {
            Ok(_) => panic!("expected unsupported bind"),
            Err(err) => err,
        };
        assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
        let err = match connect(endpoint).await {
            Ok(_) => panic!("expected unsupported connect"),
            Err(err) => err,
        };
        assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
    }
}

#[cfg(all(feature = "transport-ipc", unix))]
#[tokio::test]
async fn ipc_bind_rejects_live_listener_and_reclaims_stale_socket() {
    let ipc = TempIpcPath::new("bind");
    let endpoint = ipc.endpoint();

    // A live listener owns the path; a second bind must fail with AddrInUse.
    let listener = super::IpcListener::bind(ipc.path()).unwrap();
    let err = match super::IpcListener::bind(ipc.path()) {
        Ok(_) => panic!("expected second bind to fail"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
    drop(listener);

    // An orphaned Unix socket file with no live listener is reclaimed and usable.
    let stale = std::os::unix::net::UnixListener::bind(ipc.path()).unwrap();
    drop(stale);
    assert!(ipc.path().exists());
    let reclaimed = super::IpcListener::bind(ipc.path()).unwrap();
    assert_eq!(reclaimed.endpoint().as_deref(), Some(endpoint.as_str()));
    let path_str = ipc.path().to_string_lossy().into_owned();
    let client = tokio::spawn(async move {
        let mut s = super::connect_ipc(&path_str).await.unwrap();
        s.write_all(b"ok").await.unwrap();
        s.shutdown().await.unwrap();
    });
    let (mut accepted, _) = reclaimed.accept().await.unwrap();
    let mut buf = String::new();
    accepted.read_to_string(&mut buf).await.unwrap();
    assert_eq!(buf, "ok");
    client.await.unwrap();
    drop(reclaimed);
}

#[cfg(all(feature = "transport-ipc", unix))]
#[test]
fn ipc_bind_rejects_oversized_path() {
    let long_path = std::env::temp_dir().join("x".repeat(300));
    let err = match super::IpcListener::bind(&long_path) {
        Ok(_) => panic!("expected oversized path to fail"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}

#[cfg(all(feature = "transport-ipc", unix))]
#[tokio::test]
async fn ipc_drop_tolerates_missing_socket_file() {
    let ipc = TempIpcPath::new("drop-missing");
    let listener = super::IpcListener::bind(ipc.path()).unwrap();
    std::fs::remove_file(ipc.path()).unwrap();
    drop(listener);
    assert!(!ipc.path().exists());
}

#[cfg(all(feature = "transport-ipc", unix))]
#[tokio::test]
async fn ipc_drop_tolerates_replaced_socket_file() {
    let ipc = TempIpcPath::new("drop-dir");
    let listener = super::IpcListener::bind(ipc.path()).unwrap();
    std::fs::remove_file(ipc.path()).unwrap();
    std::fs::create_dir(ipc.path()).unwrap();
    drop(listener);
    assert!(ipc.path().is_dir());
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
#[test]
fn tls_config_rejects_unsupported_scheme_and_missing_parts() {
    let err = super::tls_config::TransportUrl::parse("tcp://127.0.0.1:1", &["tls"])
        .err()
        .expect("unsupported scheme");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert!(err.to_string().contains("unsupported scheme"));

    let no_host = super::tls_config::TransportUrl::parse("tls:foo", &["tls"]).expect("parse");
    let err = no_host.host_port().expect_err("missing host");
    assert!(err.to_string().contains("missing host"));

    let no_port =
        super::tls_config::TransportUrl::parse("tls://localhost", &["tls"]).expect("parse");
    let err = no_port.host_port().expect_err("missing port");
    assert!(err.to_string().contains("missing port"));
}

#[cfg(any(
    feature = "transport-tls",
    feature = "transport-websocket",
    feature = "transport-quic"
))]
#[test]
fn tls_config_wraps_ipv6_hosts_in_socket_bind_addr() {
    assert_eq!(
        super::tls_config::socket_bind_addr("::1", 8443),
        "[::1]:8443"
    );
    assert_eq!(
        super::tls_config::socket_bind_addr("[::1]", 8443),
        "[::1]:8443"
    );
}

#[cfg(feature = "transport-websocket")]
#[tokio::test]
async fn websocket_round_trip_exchanges_binary_frames() {
    const CLIENT_FRAME: &[u8] = &[0x00, 0xff, 0x80, 0xfe];
    const SERVER_FRAME: &[u8] = &[0xfe, 0x01, 0x00, 0xff];

    let listener = super::websocket::WebSocketListener::bind_with_frame_kind(
        "ws://127.0.0.1:0",
        crate::FrameKind::Binary,
    )
    .await
    .unwrap();
    let endpoint = listener.endpoint().unwrap();

    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 4];
        stream.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, CLIENT_FRAME);
        stream.write_all(SERVER_FRAME).await.unwrap();
        stream.flush().await.unwrap();
        stream.shutdown().await.unwrap();
    });

    let mut client = crate::TransportOptions::new()
        .with_frame_kind(crate::FrameKind::Binary)
        .connect(&endpoint)
        .await
        .unwrap();
    client.write_all(CLIENT_FRAME).await.unwrap();
    client.flush().await.unwrap();
    let mut echo = Vec::new();
    client.read_to_end(&mut echo).await.unwrap();
    assert_eq!(echo, SERVER_FRAME);
    client.shutdown().await.unwrap();
    server_task.await.unwrap();
}

#[cfg(feature = "transport-websocket")]
#[tokio::test]
async fn wss_round_trip_with_self_signed_cert() {
    let certs = super::test_certs::generate();
    let bind_url = format!(
        "wss://localhost:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = super::websocket::WebSocketListener::bind(&bind_url)
        .await
        .unwrap();
    let endpoint = listener.endpoint().unwrap();
    assert!(endpoint.starts_with("wss://localhost:"));
    assert!(!endpoint.contains("key="));

    let server_task = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 4];
        stream.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"ping");
        stream.write_all(b"pong").await.unwrap();
        stream.flush().await.unwrap();
    });

    let connect_url = format!("{endpoint}?ca={}", certs.ca_path());
    let mut client = super::websocket::connect_websocket(&connect_url)
        .await
        .unwrap();
    client.write_all(b"ping").await.unwrap();
    client.flush().await.unwrap();
    let mut echo = [0_u8; 4];
    client.read_exact(&mut echo).await.unwrap();
    assert_eq!(&echo, b"pong");
    client.shutdown().await.unwrap();
    server_task.await.unwrap();
}
