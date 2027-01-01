use crate::Error;
use crate::stream::{ServerBidiConfig, ServerBidiStream, StreamOptions};
use serde_json::json;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Stream whose writes always park forever so write-timeout behavior is deterministic.
struct StalledWriteIo;

impl AsyncRead for StalledWriteIo {
    fn poll_read(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        _buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Poll::Pending
    }
}

impl AsyncWrite for StalledWriteIo {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        _buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Poll::Pending
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Pending
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Pending
    }
}

#[tokio::test(start_paused = true)]
async fn stream_options_enforce_handshake_timeout_across_open_modes() {
    let options = StreamOptions::new()
        .with_handshake_timeout(Duration::from_millis(40))
        .with_write_timeout(Duration::from_millis(50));
    assert_eq!(options.handshake_timeout(), Some(Duration::from_millis(40)));
    assert_eq!(options.write_timeout(), Some(Duration::from_millis(50)));

    // Handshake read timeouts across all three client open modes.
    let (client, _server) = tokio::io::duplex(256);
    let err = match options.open_bidi_client(client, "bidi").await {
        Ok(_) => panic!("bidi handshake must time out when server never replies"),
        Err(err) => err,
    };
    assert!(matches!(err, Error::RequestTimeout));
    assert!(err.is_timeout());

    let (client, _server) = tokio::io::duplex(256);
    let err = match options
        .open_server_stream_client(client, "events", json!({}))
        .await
    {
        Ok(_) => panic!("server stream handshake must time out when server never replies"),
        Err(err) => err,
    };
    assert!(matches!(err, Error::RequestTimeout));

    let (client, _server) = tokio::io::duplex(256);
    let err = match options.open_client_stream(client, "upload").await {
        Ok(_) => panic!("client stream handshake must time out when server never replies"),
        Err(err) => err,
    };
    assert!(matches!(err, Error::RequestTimeout));

    // Handshake write timeout when transport stalls before ack can even be awaited.
    let err = match options.open_bidi_client(StalledWriteIo, "bidi").await {
        Ok(_) => panic!("stalled handshake write must time out"),
        Err(err) => err,
    };
    assert!(matches!(err, Error::RequestTimeout));
}

#[tokio::test(start_paused = true)]
async fn stream_writer_preserves_timeout_frame_too_large_and_io_causes() {
    // 1. Timeout cause preserved and sticky on subsequent write calls.
    let options = StreamOptions::new().with_write_timeout(Duration::from_millis(40));
    let mut bidi = options.open_bidi_server(StalledWriteIo);
    let err = loop {
        match bidi.write(json!({ "seq": 1 })).await {
            Ok(()) => {}
            Err(err) => break err,
        }
    };
    assert!(
        err.is_timeout(),
        "expected preserved timeout error, got: {err:?}"
    );
    let sticky = bidi
        .write(json!({ "seq": 2 }))
        .await
        .expect_err("timeout error must remain sticky on subsequent writes");
    assert!(sticky.is_timeout());

    // 2. FrameTooLarge cause preserved and sticky on subsequent write calls.
    let (client, server) = tokio::io::duplex(512);
    let mut bidi = StreamOptions::new()
        .with_max_frame_len(64)
        .open_bidi_server(server);
    bidi.write(json!({ "big": "x".repeat(128) }))
        .await
        .expect("initial channel send queues frame for writer task");
    let err = loop {
        match bidi.write(json!({ "small": 1 })).await {
            Ok(()) => {}
            Err(err) => break err,
        }
    };
    assert!(
        matches!(
            err,
            Error::FrameTooLarge {
                max: 64,
                framing: "json"
            }
        ),
        "expected preserved FrameTooLarge error, got: {err:?}"
    );
    let sticky = bidi
        .write(json!({ "small": 2 }))
        .await
        .expect_err("FrameTooLarge must remain sticky on subsequent writes");
    assert!(matches!(
        sticky,
        Error::FrameTooLarge {
            max: 64,
            framing: "json"
        }
    ));
    drop(client);

    // 3. BrokenPipe I/O error preserved and sticky on subsequent write calls.
    let (client, server) = tokio::io::duplex(64);
    drop(client);
    let mut bidi = StreamOptions::new().open_bidi_server(server);
    let err = loop {
        match bidi.write(json!({ "seq": 1 })).await {
            Ok(()) => {}
            Err(err) => break err,
        }
    };
    assert!(
        matches!(err, Error::Io(ref io_err) if io_err.kind() == io::ErrorKind::BrokenPipe),
        "expected preserved BrokenPipe Io error, got: {err:?}"
    );
    let sticky = bidi
        .write(json!({ "seq": 2 }))
        .await
        .expect_err("BrokenPipe error must remain sticky on subsequent writes");
    assert!(matches!(
        sticky,
        Error::Io(ref io_err) if io_err.kind() == io::ErrorKind::BrokenPipe
    ));
}

#[tokio::test(start_paused = true)]
async fn server_bidi_stream_wait_shutdown_and_reader_stop_on_shutdown() {
    let (_client, server) = tokio::io::duplex(256);
    let (tx, rx) = tokio::sync::watch::channel(false);
    let (mut bidi, _shared) = ServerBidiStream::open(
        server,
        ServerBidiConfig {
            codec: crate::codec::Codec::json(),
            write_timeout: Some(Duration::from_secs(1)),
            shutdown: Some(rx),
        },
    );
    assert!(!bidi.is_shutting_down());

    let wait = bidi.wait_shutdown();
    tokio::pin!(wait);
    let is_pending =
        std::future::poll_fn(|cx| Poll::Ready(wait.as_mut().poll(cx).is_pending())).await;
    assert!(
        is_pending,
        "wait_shutdown must suspend before shutdown triggers"
    );

    tx.send(true).expect("send shutdown signal");
    tokio::time::timeout(Duration::from_secs(1), wait)
        .await
        .expect("wait_shutdown must resolve when watch channel flips to true");
    assert!(bidi.is_shutting_down());
    assert!(
        tokio::time::timeout(Duration::from_secs(1), bidi.read())
            .await
            .expect("reader must return EOF promptly on shutdown")
            .is_none()
    );
}
