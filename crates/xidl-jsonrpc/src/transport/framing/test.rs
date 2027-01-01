use super::{DEFAULT_MAX_FRAME_LEN, FrameKind, TransportOptions};

#[test]
fn transport_options_switches_frame_kind() {
    let options = TransportOptions::default();
    assert_eq!(options.frame_kind(), FrameKind::Text);
    assert_eq!(options.max_frame_len(), DEFAULT_MAX_FRAME_LEN);
    let binary = options.with_frame_kind(FrameKind::Binary);
    assert_eq!(binary.frame_kind(), FrameKind::Binary);
    assert_ne!(options, binary);
    assert_eq!(options.with_max_frame_len(0).max_frame_len(), 1);
    assert_eq!(options.with_max_frame_len(1024).max_frame_len(), 1024);
}

#[cfg(feature = "tokio")]
#[tokio::test]
async fn transport_options_binds_and_connects_inproc_endpoint() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let endpoint = format!("inproc://framing-options-{}", std::process::id());
    let options = TransportOptions::new().with_frame_kind(FrameKind::Binary);
    let (listener, resolved) = options
        .bind(&endpoint)
        .await
        .expect("bind inproc via TransportOptions")
        .into_parts();
    assert_eq!(resolved, endpoint);

    let mut client = options
        .connect(&resolved)
        .await
        .expect("connect inproc via TransportOptions");
    let (mut server, _peer) = listener.accept().await.expect("accept inproc");
    client.write_all(b"ok").await.expect("write");
    client.shutdown().await.expect("shutdown");

    let mut received = String::new();
    server.read_to_string(&mut received).await.expect("read");
    assert_eq!(received, "ok");
}
