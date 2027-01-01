use xidl_jsonrpc::futures_util::StreamExt;
use xidlc_examples::city_jsonrpc_stream::{
    CityJsonrpcStreamApi, CityJsonrpcStreamApiAlertsResult, CityJsonrpcStreamApiClient,
    CityJsonrpcStreamApiServer, CityJsonrpcStreamService,
};

async fn next_ok<T>(reader: &mut xidl_jsonrpc::stream::Reader<'_, T>) -> T {
    reader.read().await.expect("stream item").expect("item ok")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn jsonrpc_client_calls_stream_endpoints() {
    let server = xidl_jsonrpc::Server::builder()
        .with_service(CityJsonrpcStreamApiServer::new(CityJsonrpcStreamService))
        .with_endpoint("tcp://127.0.0.1:0")
        .build()
        .await
        .expect("build server");
    let endpoint = server.endpoint().expect("server endpoint").to_string();
    let task = tokio::spawn(async move { server.serve().await });

    let client = CityJsonrpcStreamApiClient::builder()
        .with_endpoint(endpoint)
        .build()
        .await
        .expect("build client");

    let mut upload = client
        .upload_sensor()
        .await
        .expect("open upload sensor writer");
    upload
        .write(serde_json::json!({ "sensor_id": "sensor-1", "value": 42 }))
        .await
        .expect("write upload chunk");
    upload.close().await.expect("close upload sensor writer");

    let mut chat = client.chat().await.expect("open chat duplex");
    chat.write(serde_json::json!({ "room_id": "ops", "text": "hello" }))
        .await
        .expect("write chat item");
    chat.write(serde_json::json!({ "room_id": "ops", "text": "world" }))
        .await
        .expect("write second chat item");
    let first = chat
        .read()
        .await
        .expect("first chat item")
        .expect("first chat payload");
    assert_eq!(first["from"], "server");
    assert_eq!(first["text"], "echo:ops:hello");
    let second = chat
        .read()
        .await
        .expect("second chat item")
        .expect("second chat payload");
    assert_eq!(second["from"], "server");
    assert_eq!(second["text"], "echo:ops:world");
    chat.close().await.expect("close chat duplex");

    let mut alerts = client
        .alerts("pudong".to_string())
        .await
        .expect("call alerts");
    assert_eq!(next_ok(&mut alerts).await.message, "pudong:alert-0");
    assert_eq!(next_ok(&mut alerts).await.message, "pudong:alert-1");
    assert!(alerts.read().await.is_none());

    // Calling get_attribute_ops_notice directly invokes the unary getter (no shadowing).
    assert_eq!(
        client
            .get_attribute_ops_notice()
            .await
            .expect("call unary get_attribute_ops_notice"),
        "ok"
    );

    let mut notice_stream = client
        .watch_attribute_ops_notice()
        .await
        .expect("call watch_attribute_ops_notice");
    assert_eq!(next_ok(&mut notice_stream).await, "notice-1");
    assert_eq!(next_ok(&mut notice_stream).await, "notice-2");
    assert!(notice_stream.read().await.is_none());

    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn jsonrpc_bidi_stream_works_over_inproc_transport() {
    static NEXT_INPROC_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let endpoint = format!(
        "city-jsonrpc-stream-bidi-inproc-{}-{}",
        std::process::id(),
        NEXT_INPROC_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let serve_endpoint = format!("inproc://{endpoint}");
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = xidl_jsonrpc::Server::builder()
        .with_service(CityJsonrpcStreamApiServer::new(CityJsonrpcStreamService))
        .with_endpoint(serve_endpoint)
        .build()
        .await
        .expect("build inproc server");
    let client_endpoint = server.endpoint().expect("server endpoint").to_string();
    let task = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let client = CityJsonrpcStreamApiClient::builder()
        .with_endpoint(client_endpoint)
        .with_write_timeout(std::time::Duration::from_secs(5))
        .with_handshake_timeout(std::time::Duration::from_secs(5))
        .build()
        .await
        .expect("build client");

    let mut upload = client
        .upload_sensor()
        .await
        .expect("open upload sensor writer");
    upload
        .write(serde_json::json!({ "sensor_id": "sensor-inproc", "value": 7 }))
        .await
        .expect("write upload chunk");
    upload.close().await.expect("close upload sensor writer");

    let mut alerts = client
        .alerts("pudong".to_string())
        .await
        .expect("call alerts");
    assert_eq!(next_ok(&mut alerts).await.message, "pudong:alert-0");
    assert_eq!(next_ok(&mut alerts).await.message, "pudong:alert-1");
    assert!(alerts.read().await.is_none());

    let mut chat = client.chat().await.expect("open chat duplex");
    chat.write(serde_json::json!({ "room_id": "ops", "text": "inproc" }))
        .await
        .expect("write chat item");
    let reply = chat
        .read()
        .await
        .expect("chat reply item")
        .expect("chat reply payload");
    assert_eq!(reply["from"], "server");
    assert_eq!(reply["text"], "echo:ops:inproc");
    chat.close().await.expect("close chat duplex");

    let mut notice_stream = client
        .watch_attribute_ops_notice()
        .await
        .expect("call watch_attribute_ops_notice");
    assert_eq!(next_ok(&mut notice_stream).await, "notice-1");
    assert_eq!(next_ok(&mut notice_stream).await, "notice-2");
    assert!(notice_stream.read().await.is_none());

    drop(client);
    let _ = shutdown_tx.send(());
    task.await.expect("join server").expect("server exit ok");
}

struct FailingStreamService;

#[async_trait::async_trait]
impl CityJsonrpcStreamApi for FailingStreamService {
    async fn alerts<'a>(
        &'a self,
        district: String,
    ) -> Result<
        xidl_jsonrpc::stream::BoxStream<'a, CityJsonrpcStreamApiAlertsResult>,
        xidl_jsonrpc::Error,
    > {
        if district == "midfail" {
            return Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
                yield CityJsonrpcStreamApiAlertsResult {
                    message: "first-ok".to_string(),
                };
                Err(xidl_jsonrpc::Error::Rpc {
                    code: xidl_jsonrpc::ErrorCode::Custom(503),
                    message: "stream interrupted".to_string(),
                    data: None,
                })?;
            }));
        }
        Err(xidl_jsonrpc::Error::Rpc {
            code: xidl_jsonrpc::ErrorCode::Custom(404),
            message: "unknown district".to_string(),
            data: None,
        })
    }

    async fn upload_sensor<'a>(
        &'a self,
        mut stream: xidl_jsonrpc::stream::BoxStream<'a, serde_json::Value>,
    ) -> Result<(), xidl_jsonrpc::Error> {
        let mut saw_any = false;
        while let Some(item) = stream.next().await {
            let value = item?;
            saw_any = true;
            if value.get("bad").and_then(serde_json::Value::as_bool) == Some(true) {
                return Err(xidl_jsonrpc::Error::invalid_params("rejected sensor frame"));
            }
        }
        if !saw_any {
            return Err(xidl_jsonrpc::Error::invalid_params("empty upload"));
        }
        Ok(())
    }

    async fn chat(
        &self,
        _stream: xidl_jsonrpc::stream::ReaderWriter<serde_json::Value, serde_json::Value>,
    ) -> Result<(), xidl_jsonrpc::Error> {
        Ok(())
    }

    async fn get_attribute_ops_notice(&self) -> Result<String, xidl_jsonrpc::Error> {
        Ok("ok".to_string())
    }

    async fn watch_attribute_ops_notice<'a>(
        &'a self,
    ) -> Result<xidl_jsonrpc::stream::BoxStream<'a, String>, xidl_jsonrpc::Error> {
        Err(xidl_jsonrpc::Error::Rpc {
            code: xidl_jsonrpc::ErrorCode::ServerError,
            message: "watch unavailable".to_string(),
            data: None,
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn jsonrpc_trait_client_stream_and_server_error_propagation_work_end_to_end() {
    let server = xidl_jsonrpc::Server::builder()
        .with_service(CityJsonrpcStreamApiServer::new(FailingStreamService))
        .with_endpoint("tcp://127.0.0.1:0")
        .build()
        .await
        .expect("build server");
    let endpoint = server.endpoint().expect("server endpoint").to_string();
    let task = tokio::spawn(async move { server.serve().await });

    let client = CityJsonrpcStreamApiClient::builder()
        .with_endpoint(endpoint)
        .with_request_timeout(std::time::Duration::from_secs(5))
        .build()
        .await
        .expect("build client");

    // Exercise a unary RPC on the timeout-configured client without UFCS shadowing.
    let notice = client
        .get_attribute_ops_notice()
        .await
        .expect("unary attribute getter must succeed");
    assert_eq!(notice, "ok");

    // Calling @client_stream via the trait method must consume the handshake ACK
    // and return the actual stream result (including server errors).
    let ok_items = xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
        yield serde_json::json!({ "sensor_id": "s1", "value": 1 });
    });
    CityJsonrpcStreamApi::upload_sensor(&client, ok_items)
        .await
        .expect("trait upload_sensor must succeed");

    let bad_items = xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
        yield serde_json::json!({ "bad": true });
    });
    let err = CityJsonrpcStreamApi::upload_sensor(&client, bad_items)
        .await
        .expect_err("trait upload_sensor must surface server error");
    assert!(matches!(
        err,
        xidl_jsonrpc::Error::Rpc {
            code: xidl_jsonrpc::ErrorCode::InvalidParams,
            message,
            ..
        } if message == "rejected sensor frame"
    ));

    let empty_items = xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
        if false {
            yield serde_json::Value::Null;
        }
    });
    let empty_err = CityJsonrpcStreamApi::upload_sensor(&client, empty_items)
        .await
        .expect_err("empty upload_sensor must surface server error");
    assert!(matches!(
        empty_err,
        xidl_jsonrpc::Error::Rpc {
            code: xidl_jsonrpc::ErrorCode::InvalidParams,
            message,
            ..
        } if message == "empty upload"
    ));

    // Server-stream handler errors after handshake ACK must surface instead of EOF.
    let mut alerts = client
        .alerts("unknown".to_string())
        .await
        .expect("open alerts stream");
    let err = alerts
        .read()
        .await
        .expect("alerts must yield error item")
        .expect_err("alerts error must propagate");
    assert!(matches!(
        err,
        xidl_jsonrpc::Error::Rpc {
            code: xidl_jsonrpc::ErrorCode::Custom(404),
            message,
            ..
        } if message == "unknown district"
    ));
    assert!(alerts.read().await.is_none());

    // Mid-stream server errors after yielding valid items must also surface.
    let mut midfail = CityJsonrpcStreamApi::alerts(&client, "midfail".to_string())
        .await
        .expect("open midfail stream via trait");
    let first = midfail
        .next()
        .await
        .expect("first item")
        .expect("first item ok");
    assert_eq!(first.message, "first-ok");
    let err = midfail
        .next()
        .await
        .expect("mid-stream error item")
        .expect_err("mid-stream error must propagate");
    assert!(matches!(
        err,
        xidl_jsonrpc::Error::Rpc {
            code: xidl_jsonrpc::ErrorCode::Custom(503),
            message,
            ..
        } if message == "stream interrupted"
    ));
    assert!(midfail.next().await.is_none());

    // Attribute watch stream errors must also propagate instead of silent EOF.
    let mut watch = client
        .watch_attribute_ops_notice()
        .await
        .expect("open watch stream");
    let err = watch
        .read()
        .await
        .expect("watch must yield error item")
        .expect_err("watch error must propagate");
    assert!(matches!(
        err,
        xidl_jsonrpc::Error::Rpc {
            code: xidl_jsonrpc::ErrorCode::ServerError,
            message,
            ..
        } if message == "watch unavailable"
    ));
    assert!(watch.read().await.is_none());

    task.abort();
    let _ = task.await;
}
