use std::sync::{Arc, Mutex};
use xidlc_examples::city_jsonrpc_stream::{
    CityJsonrpcStreamApi, CityJsonrpcStreamApiAlertsResult, CityJsonrpcStreamApiClient,
    CityJsonrpcStreamApiServer,
};

struct DropGuard(Option<tokio::sync::oneshot::Sender<()>>);

impl Drop for DropGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

struct IdleAndLargeStreamService {
    alert_drop_tx: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
    notice_drop_tx: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
}

#[async_trait::async_trait]
impl CityJsonrpcStreamApi for IdleAndLargeStreamService {
    async fn alerts<'a>(
        &'a self,
        district: String,
    ) -> Result<
        xidl_jsonrpc::stream::BoxStream<'a, CityJsonrpcStreamApiAlertsResult>,
        xidl_jsonrpc::Error,
    > {
        if district == "large" {
            return Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
                yield CityJsonrpcStreamApiAlertsResult {
                    message: "a".repeat(5 * 1024 * 1024),
                };
            }));
        }
        let tx = self
            .alert_drop_tx
            .lock()
            .expect("lock alert_drop_tx")
            .take();
        Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
            let _guard = DropGuard(tx);
            yield CityJsonrpcStreamApiAlertsResult {
                message: format!("{district}:ready"),
            };
            std::future::pending::<()>().await;
        }))
    }

    async fn upload_sensor<'a>(
        &'a self,
        _stream: xidl_jsonrpc::stream::BoxStream<'a, serde_json::Value>,
    ) -> Result<(), xidl_jsonrpc::Error> {
        Ok(())
    }

    async fn chat(
        &self,
        _stream: xidl_jsonrpc::stream::ReaderWriter<serde_json::Value, serde_json::Value>,
    ) -> Result<(), xidl_jsonrpc::Error> {
        Ok(())
    }

    async fn get_attribute_ops_notice(&self) -> Result<String, xidl_jsonrpc::Error> {
        Ok("idle".to_string())
    }

    async fn watch_attribute_ops_notice<'a>(
        &'a self,
    ) -> Result<xidl_jsonrpc::stream::BoxStream<'a, String>, xidl_jsonrpc::Error> {
        let tx = self
            .notice_drop_tx
            .lock()
            .expect("lock notice_drop_tx")
            .take();
        Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
            let _guard = DropGuard(tx);
            yield "notice-ready".to_string();
            std::future::pending::<()>().await;
        }))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn jsonrpc_generated_server_stream_drops_on_idle_eof_shutdown_and_honors_max_frame_len() {
    const LIMIT: usize = 8 * 1024 * 1024;
    let (alert_drop_tx, mut alert_drop_rx) = tokio::sync::oneshot::channel();
    let (notice_drop_tx, mut notice_drop_rx) = tokio::sync::oneshot::channel();
    let service = IdleAndLargeStreamService {
        alert_drop_tx: Arc::new(Mutex::new(Some(alert_drop_tx))),
        notice_drop_tx: Arc::new(Mutex::new(Some(notice_drop_tx))),
    };

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = xidl_jsonrpc::Server::builder()
        .with_service(CityJsonrpcStreamApiServer::new(service))
        .with_max_frame_len(LIMIT)
        .with_shutdown_grace_period(std::time::Duration::from_secs(5))
        .with_endpoint("tcp://127.0.0.1:0")
        .build()
        .await
        .expect("build server");
    let endpoint = server.endpoint().expect("server endpoint").to_string();
    let server_task = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let client = CityJsonrpcStreamApiClient::builder()
        .with_endpoint(endpoint.clone())
        .with_max_frame_len(LIMIT)
        .with_write_timeout(std::time::Duration::from_secs(5))
        .with_handshake_timeout(std::time::Duration::from_secs(5))
        .build()
        .await
        .expect("build client");

    // (1) Custom max_frame_len propagates into server streams (> 4 MiB item succeeds).
    let mut large_stream = client
        .alerts("large".to_string())
        .await
        .expect("open large alerts stream");
    let large_item = large_stream
        .read()
        .await
        .expect("large alert item")
        .expect("large alert payload");
    assert_eq!(large_item.message.len(), 5 * 1024 * 1024);
    assert!(large_item.message.bytes().all(|b| b == b'a'));
    assert!(large_stream.read().await.is_none());

    // Default 4 MiB client must reject the 5 MiB server-stream item.
    let default_client = CityJsonrpcStreamApiClient::builder()
        .with_endpoint(endpoint)
        .build()
        .await
        .expect("build default client");
    let mut rejected_stream = default_client
        .alerts("large".to_string())
        .await
        .expect("open alerts stream with default frame limit");
    let oversize_err = rejected_stream
        .read()
        .await
        .expect("oversized stream item must yield error")
        .expect_err("default 4 MiB client must reject 5 MiB stream item");
    assert!(matches!(
        oversize_err,
        xidl_jsonrpc::Error::FrameTooLarge {
            max: 4_194_304,
            framing: "json"
        }
    ));
    drop(rejected_stream);
    drop(default_client);

    // (2) Dropping an idle @server_stream client drops the server-side stream promptly.
    let mut idle_alerts = client
        .alerts("idle".to_string())
        .await
        .expect("open idle alerts stream");
    let ready = idle_alerts
        .read()
        .await
        .expect("ready item")
        .expect("ready payload");
    assert_eq!(ready.message, "idle:ready");
    assert!(
        alert_drop_rx.try_recv().is_err(),
        "server @server_stream must remain alive while client is connected"
    );
    drop(idle_alerts);
    tokio::time::timeout(std::time::Duration::from_secs(2), alert_drop_rx)
        .await
        .expect("server @server_stream must drop promptly when client disconnects")
        .expect("alert drop signal");

    // (3) Server shutdown drops an active idle stream_source promptly before grace period.
    let mut idle_notice = client
        .watch_attribute_ops_notice()
        .await
        .expect("open idle notice watch stream");
    let first_notice = idle_notice
        .read()
        .await
        .expect("first notice")
        .expect("first notice payload");
    assert_eq!(first_notice, "notice-ready");
    assert!(
        notice_drop_rx.try_recv().is_err(),
        "server stream_source must remain alive prior to shutdown"
    );

    let _ = shutdown_tx.send(());
    tokio::time::timeout(std::time::Duration::from_secs(2), notice_drop_rx)
        .await
        .expect("server stream_source must drop promptly on shutdown")
        .expect("notice drop signal");
    tokio::time::timeout(std::time::Duration::from_secs(2), server_task)
        .await
        .expect("server must finish shutdown promptly without hitting 5s grace period")
        .expect("join server")
        .expect("server exit ok");
    assert!(
        idle_notice.read().await.is_none(),
        "client must observe EOF after server shutdown"
    );
}
