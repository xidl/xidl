use crate::Error;
use crate::stream::{ClientStreamWriter, open_bidi_server, open_server_stream_client};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn open_server_stream_client_propagates_terminal_stream_error_frame() {
    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut request = [0_u8; 128];
        let _ = server.read(&mut request).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let bidi = open_bidi_server(server);
        bidi.write_error(Error::Rpc {
            code: crate::ErrorCode::Custom(404),
            message: "district not found".to_string(),
            data: Some(json!({"district": "unknown"})),
        })
        .await
        .unwrap();
    });

    let mut reader = open_server_stream_client(client, "alerts", json!({"district": "unknown"}))
        .await
        .unwrap();
    let err = reader
        .read()
        .await
        .expect("stream must yield error item")
        .expect_err("error frame must surface as Err");
    assert!(matches!(
        err,
        Error::Rpc {
            code: crate::ErrorCode::Custom(404),
            message,
            data,
        } if message == "district not found" && data == Some(json!({"district": "unknown"}))
    ));
    assert!(reader.read().await.is_none());
    server_task.await.unwrap();
}

#[tokio::test]
async fn client_stream_writer_open_json_validates_handshake_and_propagates_errors() {
    let (client, mut server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(
                b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32601,\"message\":\"unknown\"}}\n",
            )
            .await
            .unwrap();
    });
    let err = match ClientStreamWriter::open_json(client, "upload").await {
        Ok(_) => panic!("handshake rejection must fail open_json immediately"),
        Err(err) => err,
    };
    assert!(matches!(
        err,
        Error::Rpc {
            code: crate::ErrorCode::MethodNotFound,
            message,
            ..
        } if message == "unknown"
    ));
    server_task.await.unwrap();

    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let mut bidi = open_bidi_server(server);
        let mut total = 0_i64;
        while let Some(item) = bidi.read().await {
            total += item.unwrap()["n"].as_i64().unwrap();
        }
        bidi.write(json!({"sum": total})).await.unwrap();
        bidi.close().await.unwrap();
    });

    let mut writer = ClientStreamWriter::open_json(client, "sum")
        .await
        .unwrap()
        .map_response(|value| Ok(value["sum"].as_i64().unwrap_or_default()));
    writer.write(json!({"n": 10})).await.unwrap();
    writer.write(json!({"n": 32})).await.unwrap();
    let total = writer.close().await.unwrap();
    assert_eq!(total, 42);
    server_task.await.unwrap();

    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let (outbound, mut inbound) = open_bidi_server(server).into_parts();
        while inbound.read().await.is_some() {}
        outbound
            .write_error(Error::invalid_params("bad batch"))
            .await
            .unwrap();
    });

    let mut writer = ClientStreamWriter::open_json(client, "upload")
        .await
        .unwrap();
    writer.write(json!({"x": 1})).await.unwrap();
    let err = writer.close().await.expect_err("server error must surface");
    assert!(matches!(
        err,
        Error::Rpc {
            code: crate::ErrorCode::InvalidParams,
            message,
            ..
        } if message == "bad batch"
    ));
    server_task.await.unwrap();

    // Missing response after client closes stream surfaces protocol error.
    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let (_outbound, mut inbound) = open_bidi_server(server).into_parts();
        while inbound.read().await.is_some() {}
    });
    let mut writer = ClientStreamWriter::open_json(client, "upload")
        .await
        .unwrap();
    writer.write(json!({"x": 1})).await.unwrap();
    let err = writer
        .close()
        .await
        .expect_err("missing response must error");
    assert!(matches!(err, Error::Protocol("missing stream response")));
    server_task.await.unwrap();
}

#[cfg(feature = "msgpack")]
#[tokio::test]
async fn client_stream_writer_open_msgpack_roundtrips() {
    let (client, mut server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut reader = tokio::io::BufReader::new(&mut server);
        let req: serde_json::Value = crate::codec::Codec::msgpack()
            .read(&mut reader)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(req["method"], "upload");
        crate::codec::Codec::msgpack()
            .write(
                &mut server,
                &json!({"jsonrpc": "2.0", "id": 1, "result": null}),
            )
            .await
            .unwrap();
        let mut bidi = crate::stream::open_bidi_server_msgpack(server);
        let item = bidi.read().await.unwrap().unwrap();
        assert_eq!(item, json!({"v": 7}));
        assert!(bidi.read().await.is_none());
        bidi.write(json!({"ok": true})).await.unwrap();
        bidi.close().await.unwrap();
    });

    let mut writer = ClientStreamWriter::open_msgpack(client, "upload")
        .await
        .unwrap();
    writer.write(json!({"v": 7})).await.unwrap();
    let result = writer.close().await.unwrap();
    assert_eq!(result, json!({"ok": true}));
    server_task.await.unwrap();
}

#[cfg(feature = "msgpack")]
#[tokio::test]
async fn open_bidi_server_msgpack_round_trips() {
    let (mut client, server) = tokio::io::duplex(512);
    let client_task = tokio::spawn(async move {
        crate::codec::Codec::msgpack()
            .write(&mut client, &json!({"from_client": 7}))
            .await
            .unwrap();
        let mut reader = tokio::io::BufReader::new(client);
        let reply: serde_json::Value = crate::codec::Codec::msgpack()
            .read(&mut reader)
            .await
            .unwrap()
            .expect("server msgpack frame");
        assert_eq!(reply, json!({"ping": 1}));
        assert!(
            crate::codec::Codec::msgpack()
                .read::<_, serde_json::Value>(&mut reader)
                .await
                .unwrap()
                .is_none()
        );
    });
    let mut reader_writer = crate::stream::open_bidi_server_msgpack(server);
    let inbound = reader_writer.read().await.unwrap().unwrap();
    assert_eq!(inbound, json!({"from_client": 7}));
    reader_writer.write(json!({"ping": 1})).await.unwrap();
    reader_writer.close().await.unwrap();
    client_task.await.unwrap();
}

#[tokio::test]
async fn stream_options_enforce_custom_max_frame_len() {
    let options = crate::stream::StreamOptions::default().with_max_frame_len(128);
    assert_eq!(options.max_frame_len(), 128);
    assert_eq!(
        crate::stream::StreamOptions::new()
            .with_max_frame_len(0)
            .max_frame_len(),
        1
    );

    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let mut bidi = options.open_bidi_server(server);
        let item = bidi.read().await.unwrap().unwrap();
        assert_eq!(item, json!({"ok": 1}));
        bidi.write(json!({"oversized": "x".repeat(200)}))
            .await
            .unwrap();
        let err = bidi
            .close()
            .await
            .expect_err("server stream write above custom limit must fail");
        assert!(matches!(
            err,
            Error::FrameTooLarge {
                max: 128,
                framing: "json"
            }
        ));
    });

    let mut bidi = options.open_bidi_client(client, "bidi").await.unwrap();
    bidi.write(json!({"ok": 1})).await.unwrap();
    assert!(bidi.read().await.is_none());
    bidi.close().await.unwrap();
    server_task.await.unwrap();

    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let large = format!("{{\"data\":\"{}\"}}\n", "x".repeat(200));
        server.write_all(large.as_bytes()).await.unwrap();
        server.shutdown().await.unwrap();
    });
    let mut reader = options
        .open_server_stream_client(client, "events", json!({}))
        .await
        .unwrap();
    let err = reader
        .read()
        .await
        .expect("stream must yield frame-limit error")
        .expect_err("frame above custom limit must fail");
    assert!(matches!(
        err,
        Error::FrameTooLarge {
            max: 128,
            framing: "json"
        }
    ));
    server_task.await.unwrap();

    let (client, server) = tokio::io::duplex(1024);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let mut bidi = options.open_bidi_server(server);
        let item = bidi.read().await.unwrap().unwrap();
        assert_eq!(item, json!({"n": 5}));
        assert!(bidi.read().await.is_none());
        bidi.write(json!({"sum": 5})).await.unwrap();
        bidi.close().await.unwrap();
    });
    let mut writer = options.open_client_stream(client, "upload").await.unwrap();
    writer.write(json!({"n": 5})).await.unwrap();
    let response = writer.close().await.unwrap();
    assert_eq!(response, json!({"sum": 5}));
    server_task.await.unwrap();

    #[cfg(feature = "msgpack")]
    {
        let mp_options = crate::stream::StreamOptions::new()
            .with_max_frame_len(256)
            .with_msgpack();
        assert_eq!(mp_options.max_frame_len(), 256);
    }
}

#[tokio::test]
async fn client_stream_writer_surfaces_early_server_error_without_deadlock() {
    // Small 128-byte buffer forces full-duplex backpressure while both sides write larger payloads.
    let (client, server) = tokio::io::duplex(128);
    let server_task = tokio::spawn(async move {
        let mut server = server;
        let mut req = [0_u8; 128];
        let _ = server.read(&mut req).await.unwrap();
        server
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\n")
            .await
            .unwrap();
        let (outbound, mut inbound) = open_bidi_server(server).into_parts();
        let _first = inbound.read().await.expect("first client chunk").unwrap();
        outbound
            .write_error(Error::custom(
                413,
                "upload quota exceeded",
                Some(json!({ "reason": "x".repeat(256) })),
            ))
            .await
            .unwrap();
    });

    let mut writer = ClientStreamWriter::open_json(client, "upload")
        .await
        .unwrap();
    let err = tokio::time::timeout(std::time::Duration::from_secs(2), async move {
        for idx in 0..200 {
            if let Err(err) = writer
                .write(json!({ "idx": idx, "chunk": "y".repeat(256) }))
                .await
            {
                return err;
            }
        }
        writer.close().await.expect_err("early rejection must fail")
    })
    .await
    .expect("early server StreamErrorFrame must not deadlock against client writes");

    assert!(
        matches!(
            err,
            Error::Rpc {
                code: crate::ErrorCode::Custom(413),
                ref message,
                ..
            } if message == "upload quota exceeded"
        ),
        "expected preserved server Rpc error instead of BrokenPipe, got: {err:?}"
    );
    server_task.await.unwrap();
}
