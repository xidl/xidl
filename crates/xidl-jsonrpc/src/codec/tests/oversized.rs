use super::super::Codec;
use serde_json::json;
use tokio::io::{AsyncWriteExt, BufReader};

#[tokio::test]
async fn json_codec_drains_multi_chunk_oversized_line_without_smuggling() {
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let smuggled = format!(
        "{}{{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"smuggled\"}}\n",
        " ".repeat(super::super::MAX_FRAME_LEN + 24 * 1024)
    );
    let writer_task = tokio::spawn(async move {
        writer.write_all(smuggled.as_bytes()).await.unwrap();
        writer.write_all(b"{\"ok\":true}\n").await.unwrap();
        writer.shutdown().await.unwrap();
    });

    let mut reader = BufReader::new(reader);
    let err = Codec::Json
        .read_framed::<_, serde_json::Value>(&mut reader)
        .await
        .expect_err("multi-chunk oversized frame must be rejected");
    assert!(matches!(
        err,
        super::super::FrameReadError::Recoverable(crate::Error::FrameTooLarge {
            max,
            framing: "json"
        }) if max == super::super::MAX_FRAME_LEN
    ));

    let next = Codec::Json
        .read::<_, serde_json::Value>(&mut reader)
        .await
        .unwrap()
        .expect("next legitimate line must parse after full drain");
    assert_eq!(next, json!({"ok": true}));
    writer_task.await.unwrap();
}

#[tokio::test]
async fn json_codec_marks_over_drain_budget_line_as_fatal() {
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let total = super::super::MAX_FRAME_LEN + super::super::MAX_DRAIN_LEN + 1024;
    let writer_task = tokio::spawn(async move {
        let chunk = vec![b'x'; 16 * 1024];
        let mut remaining = total;
        while remaining > 0 {
            let n = remaining.min(chunk.len());
            if writer.write_all(&chunk[..n]).await.is_err() {
                break;
            }
            remaining -= n;
        }
        let _ = writer.write_all(b"\n").await;
    });

    let mut reader = BufReader::new(reader);
    let err = Codec::Json
        .read_framed::<_, serde_json::Value>(&mut reader)
        .await
        .expect_err("frame exceeding drain budget must fail fatally");
    assert!(matches!(
        err,
        super::super::FrameReadError::Fatal(crate::Error::FrameTooLarge {
            max,
            framing: "json"
        }) if max == super::super::MAX_FRAME_LEN
    ));
    drop(reader);
    writer_task.await.unwrap();
}

#[test]
fn json_codec_rejects_oversized_outbound_frame() {
    let oversized = "x".repeat(super::super::MAX_FRAME_LEN + 1);
    let err = Codec::Json
        .encode(&oversized)
        .expect_err("oversized json encode must fail");
    assert!(matches!(
        err,
        crate::Error::FrameTooLarge {
            max,
            framing: "json"
        } if max == super::super::MAX_FRAME_LEN
    ));
}

#[cfg(feature = "msgpack")]
#[test]
fn msgpack_codec_rejects_oversized_outbound_frame() {
    let oversized = "x".repeat(super::super::MAX_FRAME_LEN + 1);
    let err = Codec::Msgpack
        .encode(&oversized)
        .expect_err("oversized msgpack encode must fail");
    assert!(matches!(
        err,
        crate::Error::FrameTooLarge {
            max,
            framing: "msgpack"
        } if max == super::super::MAX_FRAME_LEN
    ));
}

#[cfg(feature = "msgpack")]
#[tokio::test]
async fn msgpack_codec_fails_fatally_on_huge_length_prefix_without_draining() {
    let (mut writer, reader) = tokio::io::duplex(64);
    writer.write_all(&u32::MAX.to_be_bytes()).await.unwrap();
    let mut reader = BufReader::new(reader);
    let err = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        Codec::Msgpack.read_framed::<_, serde_json::Value>(&mut reader),
    )
    .await
    .expect("huge msgpack prefix must fail immediately without waiting for 4GiB")
    .expect_err("huge msgpack prefix must fail");
    assert!(matches!(
        err,
        super::super::FrameReadError::Fatal(crate::Error::FrameTooLarge {
            max,
            framing: "msgpack"
        }) if max == super::super::MAX_FRAME_LEN
    ));
    drop(writer);
}
