#![cfg(all(not(tarpaulin_include), feature = "server", feature = "ws-client"))]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::{self, Body};
use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt, stream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;
use xidl_rust_axum::stream::{
    boxed_ndjson, boxed_sse, decode_ndjson_body, encode_ndjson_body, open_bidi_client,
    open_bidi_client_with_headers, open_bidi_server, open_sse, sse_response,
};
use xidl_rust_axum::{Error, ErrorBody};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct Payload {
    value: u32,
}

async fn spawn_router(router: Router) -> (SocketAddr, JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (addr, handle)
}

async fn stop_server(handle: JoinHandle<()>) {
    handle.abort();
    let _ = handle.await;
}

#[tokio::test]
async fn bidi_client_and_server_round_trip_and_transport_errors() {
    let app = Router::new().route(
        "/ws",
        get(|ws: WebSocketUpgrade| async move {
            ws.on_upgrade(|socket| async move {
                let mut stream = open_bidi_server::<Payload, Payload>(socket);
                assert_eq!(stream.read().await.unwrap().unwrap(), Payload { value: 1 });
                stream.write(Payload { value: 2 }).await.unwrap();
                stream
                    .error_sender()
                    .unwrap()
                    .send(Err(Error::new(409, "boom")))
                    .await
                    .unwrap();
            })
        }),
    );
    let (addr, handle) = spawn_router(app).await;

    let mut client = open_bidi_client::<Payload, Payload>(&format!("ws://{addr}/ws"))
        .await
        .unwrap();
    client.write(Payload { value: 1 }).await.unwrap();
    assert_eq!(client.read().await.unwrap().unwrap(), Payload { value: 2 });
    let err = client.read().await.unwrap().unwrap_err();
    assert_eq!(err.code, 409);

    stop_server(handle).await;
}

#[tokio::test]
async fn bidi_server_reports_invalid_json_payloads() {
    let (tx, rx) = oneshot::channel();
    let tx = Arc::new(Mutex::new(Some(tx)));
    let app = Router::new().route(
        "/ws",
        get(move |ws: WebSocketUpgrade| {
            let tx = Arc::clone(&tx);
            async move {
                ws.on_upgrade(move |socket| async move {
                    let mut stream = open_bidi_server::<Payload, Payload>(socket);
                    let result = stream.read().await.unwrap();
                    tx.lock().unwrap().take().unwrap().send(result).unwrap();
                })
            }
        }),
    );
    let (addr, handle) = spawn_router(app).await;

    let (mut socket, _) = connect_async(format!("ws://{addr}/ws")).await.unwrap();
    socket
        .send(TungsteniteMessage::Text("not-json".into()))
        .await
        .unwrap();
    let err = rx.await.unwrap().unwrap_err();
    assert_eq!(err.code, 400);

    stop_server(handle).await;
}

#[tokio::test]
async fn bidi_client_reports_invalid_server_payloads_and_custom_headers() {
    let app = Router::new()
        .route(
            "/invalid",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket| async move {
                    socket.send(Message::Text("not-json".into())).await.unwrap();
                })
            }),
        )
        .route(
            "/headers",
            get(|headers: HeaderMap, ws: WebSocketUpgrade| async move {
                assert_eq!(headers.get("x-test").unwrap(), "header-value");
                ws.on_upgrade(|socket| async move {
                    let mut stream = open_bidi_server::<Payload, Payload>(socket);
                    let inbound = stream.read().await.unwrap().unwrap();
                    stream.write(inbound).await.unwrap();
                })
            }),
        )
        .route(
            "/error-body",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket| async move {
                    socket
                        .send(Message::Text(r#"{"code":418,"msg":"teapot"}"#.into()))
                        .await
                        .unwrap();
                })
            }),
        );
    let (addr, handle) = spawn_router(app).await;

    let mut client = open_bidi_client::<Payload, Payload>(&format!("ws://{addr}/invalid"))
        .await
        .unwrap();
    let err = client.read().await.unwrap().unwrap_err();
    assert_eq!(err.code, 400);

    let mut headers = HeaderMap::new();
    headers.insert("x-test", "header-value".parse().unwrap());
    let mut client =
        open_bidi_client_with_headers::<Payload, Payload>(&format!("ws://{addr}/headers"), headers)
            .await
            .unwrap();
    client.write(Payload { value: 7 }).await.unwrap();
    assert_eq!(client.read().await.unwrap().unwrap(), Payload { value: 7 });

    let mut client = open_bidi_client_with_headers::<Payload, Payload>(
        &format!("ws://{addr}/error-body"),
        HeaderMap::new(),
    )
    .await
    .unwrap();
    let err = client.read().await.unwrap().unwrap_err();
    assert_eq!(err.code, 418);
    assert_eq!(err.message, "teapot");

    stop_server(handle).await;
}

#[tokio::test]
async fn open_sse_covers_success_and_error_responses() {
    let app = Router::new()
        .route(
            "/ok",
            get(|| async {
                sse_response(boxed_sse(stream::iter(vec![
                    Ok(Payload { value: 1 }),
                    Err(Error::new(410, "gone")),
                ])))
                .await
            }),
        )
        .route(
            "/err",
            get(|| async {
                (
                    StatusCode::NOT_FOUND,
                    Json(ErrorBody {
                        code: 404,
                        msg: "missing".into(),
                    }),
                )
            }),
        )
        .route(
            "/complete",
            get(|| async {
                sse_response(boxed_sse(stream::iter(vec![Ok::<_, Error>(Payload {
                    value: 9,
                })])))
                .await
            }),
        )
        .route(
            "/heartbeat",
            get(|| async {
                let wire =
                    ": heartbeat\r\n\r\nevent:\r\ndata: \"雪\"\r\n\r\nevent: complete\r\ndata: {}\r\n\r\n";
                let chunks = wire
                    .as_bytes()
                    .iter()
                    .map(|byte| {
                        Ok::<_, std::io::Error>(axum::body::Bytes::copy_from_slice(&[*byte]))
                    })
                    .collect::<Vec<_>>();
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    Body::from_stream(stream::iter(chunks)),
                )
            }),
        )
        .route(
            "/eof",
            get(|| async {
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    "event: next\ndata: {\"value\":4}\n",
                )
            }),
        );
    let (addr, handle) = spawn_router(app).await;
    let http = reqwest::Client::new();

    let req = http.get(format!("http://{addr}/ok")).build().unwrap();
    let mut reader = open_sse::<Payload, Error>(&http, req).await.unwrap();
    assert_eq!(reader.read().await.unwrap().unwrap(), Payload { value: 1 });
    let err = reader.read().await.unwrap().unwrap_err();
    assert!(matches!(
        err,
        xidl_rust_axum::stream::StreamError::Failed(Error { code: 410, .. })
    ));

    let req = http.get(format!("http://{addr}/err")).build().unwrap();
    let err = match open_sse::<Payload, Error>(&http, req).await {
        Err(err) => err,
        Ok(_) => panic!("expected non-success response"),
    };
    assert_eq!(err.code, 404);

    let req = http.get(format!("http://{addr}/complete")).build().unwrap();
    let mut reader = open_sse::<Payload, Error>(&http, req).await.unwrap();
    assert_eq!(reader.read().await.unwrap().unwrap(), Payload { value: 9 });
    assert!(reader.read().await.is_none());

    let req = http
        .get(format!("http://{addr}/heartbeat"))
        .build()
        .unwrap();
    let mut reader = open_sse::<String, Error>(&http, req).await.unwrap();
    assert_eq!(reader.read().await.unwrap().unwrap(), "雪");
    assert!(reader.read().await.is_none());
    assert_eq!(
        reader.outcome(),
        Some(xidl_rust_axum::stream::StreamOutcome::Completed)
    );

    let req = http.get(format!("http://{addr}/eof")).build().unwrap();
    let mut reader = open_sse::<Payload, Error>(&http, req).await.unwrap();
    assert!(matches!(
        reader.read().await.unwrap(),
        Err(xidl_rust_axum::stream::StreamError::Interrupted(_))
    ));
    assert_eq!(
        reader.outcome(),
        Some(xidl_rust_axum::stream::StreamOutcome::Interrupted)
    );

    stop_server(handle).await;
}

#[tokio::test]
async fn ndjson_helpers_cover_success_streaming_and_stream_errors() {
    let app = Router::new().route(
        "/echo",
        post(|body: Body| async move {
            let bytes = body::to_bytes(body, usize::MAX).await.unwrap();
            String::from_utf8(bytes.to_vec()).unwrap()
        }),
    );
    let (addr, handle) = spawn_router(app).await;
    let http = reqwest::Client::new();

    let body = encode_ndjson_body(boxed_ndjson(stream::iter(vec![
        Ok(Payload { value: 1 }),
        Ok(Payload { value: 2 }),
    ])));
    let text = http
        .post(format!("http://{addr}/echo"))
        .body(body)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(
        text.lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>(),
        vec![
            serde_json::json!({"t":"next", "seq":1, "data":{"value":1}}),
            serde_json::json!({"t":"next", "seq":2, "data":{"value":2}}),
            serde_json::json!({"t":"complete"}),
        ]
    );

    let mut stream = decode_ndjson_body::<Payload>(Body::from(
        "{\"t\":\"next\",\"data\":{\"value\":3}}\nnot-json\n",
    ));
    assert_eq!(stream.next().await.unwrap().unwrap(), Payload { value: 3 });
    let err = stream.next().await.unwrap().unwrap_err();
    assert_eq!(err.code, 400);

    let body = encode_ndjson_body::<Payload>(boxed_ndjson(stream::iter(vec![Err(Error::new(
        500, "fail",
    ))])));
    let response = http
        .post(format!("http://{addr}/echo"))
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let text = response.text().await.unwrap();
    let lines = text
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        lines,
        vec![serde_json::json!(
            {"t":"error","error":{"status":500,"body":{"code":500,"msg":"fail"}}}
        )]
    );

    stop_server(handle).await;
}

#[tokio::test]
async fn decode_ndjson_body_reports_codec_errors_for_invalid_utf8() {
    let mut stream = decode_ndjson_body::<Payload>(Body::from(vec![0xff_u8, b'\n']));
    let err = stream.next().await.unwrap().unwrap_err();
    assert_eq!(err.code, 400);
    assert!(
        err.message.starts_with("NDJSON transport:"),
        "{}",
        err.message
    );
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn bidi_peer_close_flushes_the_handshake_reply() {
    let router = Router::new().route(
        "/ws",
        get(|ws: WebSocketUpgrade| async move {
            ws.on_upgrade(|socket| async move {
                let mut stream = open_bidi_server::<Payload, Payload>(socket);
                while let Some(payload) = stream.read().await {
                    stream.write(payload.unwrap()).await.unwrap();
                }
            })
        }),
    );
    let (addr, handle) = spawn_router(router).await;
    for custom_headers in [false, true] {
        let url = format!("ws://{addr}/ws");
        let mut client = if custom_headers {
            let mut headers = HeaderMap::new();
            headers.insert("x-version", "v2".parse().unwrap());
            open_bidi_client_with_headers::<Payload, Payload>(&url, headers)
                .await
                .unwrap()
        } else {
            open_bidi_client::<Payload, Payload>(&url).await.unwrap()
        };
        client.write(Payload { value: 7 }).await.unwrap();
        let echoed = tokio::time::timeout(std::time::Duration::from_secs(5), client.read())
            .await
            .unwrap();
        assert_eq!(echoed.unwrap().unwrap(), Payload { value: 7 });
        client.close();
        let closed = tokio::time::timeout(std::time::Duration::from_secs(5), client.read())
            .await
            .unwrap();
        assert!(
            closed.is_none(),
            "normal peer close must not be a transport error: {closed:?}"
        );
        assert!(client.read().await.is_none());
    }
    stop_server(handle).await;
}
