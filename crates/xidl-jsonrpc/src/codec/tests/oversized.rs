use super::super::{Codec, DEFAULT_MAX_FRAME_LEN};
use serde_json::json;
use tokio::io::{AsyncWriteExt, BufReader};

#[tokio::test]
async fn json_codec_drains_multi_chunk_oversized_line_without_smuggling() {
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let smuggled = format!(
        "{}{{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"smuggled\"}}\n",
        " ".repeat(DEFAULT_MAX_FRAME_LEN + 24 * 1024)
    );
    let writer_task = tokio::spawn(async move {
        writer.write_all(smuggled.as_bytes()).await.unwrap();
        writer.write_all(b"{\"ok\":true}\n").await.unwrap();
        writer.shutdown().await.unwrap();
    });

    let mut reader = BufReader::new(reader);
    let err = Codec::json()
        .read_framed::<_, serde_json::Value>(&mut reader)
        .await
        .expect_err("multi-chunk oversized frame must be rejected");
    assert!(matches!(
        err,
        super::super::FrameReadError::Recoverable(crate::Error::FrameTooLarge {
            max,
            framing: "json"
        }) if max == DEFAULT_MAX_FRAME_LEN
    ));

    let next = Codec::json()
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
    let total = DEFAULT_MAX_FRAME_LEN * 2 + 1024;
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
    let err = Codec::json()
        .read_framed::<_, serde_json::Value>(&mut reader)
        .await
        .expect_err("frame exceeding drain budget must fail fatally");
    assert!(matches!(
        err,
        super::super::FrameReadError::Fatal(crate::Error::FrameTooLarge {
            max,
            framing: "json"
        }) if max == DEFAULT_MAX_FRAME_LEN
    ));
    drop(reader);
    writer_task.await.unwrap();
}

#[test]
fn json_codec_rejects_oversized_outbound_frame() {
    let oversized = "x".repeat(DEFAULT_MAX_FRAME_LEN + 1);
    let err = Codec::json()
        .encode(&oversized)
        .expect_err("oversized json encode must fail");
    assert!(matches!(
        err,
        crate::Error::FrameTooLarge {
            max,
            framing: "json"
        } if max == DEFAULT_MAX_FRAME_LEN
    ));
}

#[cfg(feature = "msgpack")]
#[test]
fn msgpack_codec_rejects_oversized_outbound_frame() {
    let oversized = "x".repeat(DEFAULT_MAX_FRAME_LEN + 1);
    let err = Codec::msgpack()
        .encode(&oversized)
        .expect_err("oversized msgpack encode must fail");
    assert!(matches!(
        err,
        crate::Error::FrameTooLarge {
            max,
            framing: "msgpack"
        } if max == DEFAULT_MAX_FRAME_LEN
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
        Codec::msgpack().read_framed::<_, serde_json::Value>(&mut reader),
    )
    .await
    .expect("huge msgpack prefix must fail immediately without waiting for 4GiB")
    .expect_err("huge msgpack prefix must fail");
    assert!(matches!(
        err,
        super::super::FrameReadError::Fatal(crate::Error::FrameTooLarge {
            max,
            framing: "msgpack"
        }) if max == DEFAULT_MAX_FRAME_LEN
    ));
    drop(writer);
}

#[tokio::test]
async fn codec_respects_custom_max_frame_len_and_clamps_zero() {
    let clamped = Codec::json().with_max_frame_len(0);
    assert_eq!(clamped.max_frame_len(), 1);

    let small_json = Codec::json().with_max_frame_len(32);
    let err = small_json
        .encode(&json!({"payload": "x".repeat(40)}))
        .expect_err("payload above custom json limit must fail");
    assert!(matches!(
        err,
        crate::Error::FrameTooLarge {
            max: 32,
            framing: "json"
        }
    ));

    let large_limit = DEFAULT_MAX_FRAME_LEN + 64 * 1024;
    let large_json = Codec::json().with_max_frame_len(large_limit);
    let large_value = json!({"blob": "a".repeat(DEFAULT_MAX_FRAME_LEN + 1024)});
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let expected = large_value.clone();
    let task = tokio::spawn(async move {
        large_json.write(&mut writer, &large_value).await.unwrap();
        writer.shutdown().await.unwrap();
    });
    let mut reader = BufReader::new(reader);
    let decoded: serde_json::Value = large_json.read(&mut reader).await.unwrap().unwrap();
    assert_eq!(decoded, expected);
    task.await.unwrap();

    #[cfg(feature = "msgpack")]
    {
        let small_mp = Codec::json().with_max_frame_len(32).with_msgpack();
        assert_eq!(small_mp.max_frame_len(), 32);
        let err = small_mp
            .encode(&json!({"payload": "x".repeat(40)}))
            .expect_err("payload above custom msgpack limit must fail");
        assert!(matches!(
            err,
            crate::Error::FrameTooLarge {
                max: 32,
                framing: "msgpack"
            }
        ));
    }
}

#[tokio::test]
async fn json_codec_with_small_max_frame_len_resyncs_multi_chunk_oversized_line() {
    let codec = Codec::json().with_max_frame_len(64);
    let (mut writer, reader) = tokio::io::duplex(256);
    let writer_task = tokio::spawn(async move {
        // First write has 96 bytes (> 64 limit, <= 128 total drain budget) and NO newline yet.
        writer.write_all(&[b'a'; 96]).await.unwrap();
        writer.flush().await.unwrap();
        tokio::task::yield_now().await;
        writer.write_all(b"\n{\"ok\":1}\n").await.unwrap();
        writer.shutdown().await.unwrap();
    });

    let mut reader = BufReader::new(reader);
    let err = codec
        .read_framed::<_, serde_json::Value>(&mut reader)
        .await
        .expect_err("96-byte frame must exceed 64-byte limit");
    assert!(matches!(
        err,
        super::super::FrameReadError::Recoverable(crate::Error::FrameTooLarge {
            max: 64,
            framing: "json"
        })
    ));
    let next: serde_json::Value = codec
        .read(&mut reader)
        .await
        .unwrap()
        .expect("subsequent frame within drain budget must resync cleanly");
    assert_eq!(next, json!({"ok": 1}));
    writer_task.await.unwrap();
}

#[cfg(feature = "msgpack")]
#[tokio::test]
async fn msgpack_codec_marks_truncated_oversized_payload_as_fatal() {
    let codec = Codec::msgpack().with_max_frame_len(64);
    let (mut writer, reader) = tokio::io::duplex(256);
    writer.write_all(&80_u32.to_be_bytes()).await.unwrap();
    writer.write_all(&[0_u8; 16]).await.unwrap();
    writer.shutdown().await.unwrap();

    let mut reader = BufReader::new(reader);
    let err = codec
        .read_framed::<_, serde_json::Value>(&mut reader)
        .await
        .expect_err("truncated oversized msgpack frame must fail");
    assert!(matches!(
        err,
        super::super::FrameReadError::Fatal(crate::Error::FrameTooLarge {
            max: 64,
            framing: "msgpack"
        })
    ));
}
