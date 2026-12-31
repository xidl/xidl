#[cfg(all(feature = "transport-ipc", unix))]
use super::super::test_ipc::TempIpcPath;
#[cfg(feature = "transport-websocket")]
use crate::transport::Listener;

#[cfg(all(feature = "transport-ipc", unix))]
#[tokio::test]
async fn ipc_bind_refuses_to_delete_regular_file_or_symlink() {
    let ipc = TempIpcPath::new("regular-file");
    std::fs::write(ipc.path(), b"keep-me").unwrap();
    let err = match super::super::IpcListener::bind(ipc.path()) {
        Ok(_) => panic!("ipc bind must not delete a regular file"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
    assert_eq!(std::fs::read(ipc.path()).unwrap(), b"keep-me");

    let link = TempIpcPath::new("symlink");
    std::os::unix::fs::symlink(ipc.path(), link.path()).unwrap();
    let err = match super::super::IpcListener::bind(link.path()) {
        Ok(_) => panic!("ipc bind must not delete a symlink"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
    assert!(
        std::fs::symlink_metadata(link.path())
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
#[test]
fn tls_config_strips_ipv6_brackets_and_sanitizes_ws_query_params() {
    let name = super::super::tls_config::server_name("[::1]", None).expect("ipv6 server name");
    assert_eq!(name.to_str(), "::1");

    #[cfg(feature = "transport-websocket")]
    {
        let parsed = super::super::tls_config::TransportUrl::parse(
            "wss://example.com:8443/rpc?token=abc&ca=/secret/ca.pem&server_name=override",
            &["ws", "wss"],
        )
        .expect("parse wss url");
        assert_eq!(
            parsed.sanitized_ws_url(),
            "wss://example.com:8443/rpc?token=abc"
        );

        let only_ca = super::super::tls_config::TransportUrl::parse(
            "wss://example.com:8443/rpc?ca=/secret/ca.pem",
            &["ws", "wss"],
        )
        .expect("parse wss url");
        assert_eq!(only_ca.sanitized_ws_url(), "wss://example.com:8443/rpc");
    }
}

#[cfg(feature = "transport-websocket")]
#[tokio::test]
async fn wss_without_ca_rejects_untrusted_self_signed_certificate() {
    let certs = super::super::test_certs::generate();
    let bind_url = format!(
        "wss://localhost:0?cert={}&key={}",
        certs.cert_path(),
        certs.key_path()
    );
    let listener = super::super::websocket::WebSocketListener::bind(&bind_url)
        .await
        .unwrap();
    let endpoint = listener.endpoint().unwrap();
    let err = match super::super::websocket::connect_websocket(&endpoint).await {
        Ok(_) => panic!("self-signed wss cert must be rejected when using default webpki roots"),
        Err(err) => err,
    };
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("certificate")
            || message.contains("unknownissuer")
            || message.contains("tls"),
        "expected TLS verification failure from default roots, got: {err}"
    );
    drop(listener);
}
