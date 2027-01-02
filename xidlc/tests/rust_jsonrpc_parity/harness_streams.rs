pub(crate) const HARNESS_STREAMS_SRC: &str = r##"
    // 5. Attributes & streaming (@server_stream, @client_stream, @bidi_stream, watch_attribute_*).
    assert_eq!(client.get_attribute_region().await.expect("region"), "ap-east");
    assert_eq!(
        client.get_attribute_active_mode().await.expect("mode"),
        "initial"
    );
    client
        .set_attribute_active_mode("turbo".to_string())
        .await
        .expect("set mode");
    let mut watch_mode = client
        .watch_attribute_active_mode()
        .await
        .expect("watch active_mode");
    assert_eq!(
        watch_mode.read().await.expect("item 1").expect("ok 1"),
        "turbo"
    );
    assert_eq!(
        watch_mode.read().await.expect("item 2").expect("ok 2"),
        "updated"
    );
    assert!(watch_mode.read().await.is_none());

    // @server_stream with `io` and `endpoint` parameter names (verifies zero local shadowing!).
    let mut entries_stream = client
        .stream_entries("io-val".to_string(), "ep-val".to_string(), Some(2))
        .await
        .expect("stream_entries");
    let first_entry = entries_stream
        .read()
        .await
        .expect("entry 0")
        .expect("entry 0 ok");
    assert_eq!(first_entry.base.id, "io-val:ep-val:0");
    let second_entry = entries_stream
        .read()
        .await
        .expect("entry 1")
        .expect("entry 1 ok");
    assert_eq!(second_entry.base.id, "io-val:ep-val:1");
    assert!(entries_stream.read().await.is_none());

    // @server_stream `SingleOutput` happy path + custom exception propagation + `Empty` (`stream_raw`).
    let mut ok_deltas = client
        .stream_deltas("acc-1".to_string())
        .await
        .expect("open deltas");
    assert_eq!(
        ok_deltas.read().await.expect("d0").expect("d0 ok").delta_cents,
        50
    );
    assert_eq!(
        ok_deltas.read().await.expect("d1").expect("d1 ok").delta_cents,
        -20
    );
    assert!(ok_deltas.read().await.is_none());

    let mut denied_stream = client
        .stream_deltas("denied".to_string())
        .await
        .expect("open denied stream");
    let stream_err = denied_stream
        .read()
        .await
        .expect("terminal error frame")
        .expect_err("must be error");
    let stream_not_found =
        EntryNotFound::from_rpc_error(&stream_err).expect("rehydrate stream EntryNotFound");
    assert_eq!(stream_not_found.entry_id, "denied");

    let mut raw_stream = client
        .stream_raw("ledger".to_string())
        .await
        .expect("open stream_raw");
    let raw_item = raw_stream.read().await.expect("raw item").expect("raw ok");
    assert_eq!(raw_item["topic"], "ledger");
    assert_eq!(raw_item["seq"], 1);
    assert!(raw_stream.read().await.is_none());

    // @client_stream inherent Writer happy path + custom exception propagation on abort.
    let mut uploader = client.upload_entries().await.expect("open upload writer");
    uploader
        .write(serde_json::json!({ "line": "a" }))
        .await
        .expect("write a");
    uploader
        .write(serde_json::json!({ "line": "b" }))
        .await
        .expect("write b");
    assert_eq!(uploader.close().await.expect("close upload"), 2);

    let mut aborted_upload = client
        .upload_entries()
        .await
        .expect("open aborting upload");
    aborted_upload
        .write(serde_json::json!({ "abort": true }))
        .await
        .expect("write abort");
    let abort_err = aborted_upload.close().await.expect_err("abort must fail");
    assert_eq!(EmptyFault::from_rpc_error(&abort_err), Some(EmptyFault {}));

    // @bidi_stream via BOTH inherent duplex AND `<Client as Trait>` proxy bridge!
    let mut bidi = client.live_sync().await.expect("open bidi");
    bidi.write(serde_json::json!({ "inbound": "ping" }))
        .await
        .expect("bidi write");
    let reply = bidi.read().await.expect("bidi item").expect("bidi ok");
    assert_eq!(reply["outbound"], "ack:ping");
    bidi.close().await.expect("close bidi");

    struct ProxyLedger<S>(LedgerServiceClient<S>);
    #[async_trait::async_trait]
    impl<S> LedgerService for ProxyLedger<S>
    where
        S: xidl_jsonrpc::Stream + Unpin + Send + 'static,
    {
        async fn ping(&self) -> Result<GlobalPing, xidl_jsonrpc::Error> { self.0.ping().await }
        async fn get_entry(&self, a: String, b: Option<bool>) -> Result<LedgerEntry, xidl_jsonrpc::Error> { self.0.get_entry(a, b).await }
        async fn adjust_balance(&self, a: String, b: i32) -> Result<LedgerServiceAdjustBalanceResult, xidl_jsonrpc::Error> { self.0.adjust_balance(a, b).await }
        async fn single_out_only(&self, a: String) -> Result<Option<String>, xidl_jsonrpc::Error> { self.0.single_out_only(a).await }
        async fn publish_event(&self, e: LedgerEvent) -> Result<(), xidl_jsonrpc::Error> { self.0.publish_event(e).await }
        async fn record_audit(&self, a: String, t: TagList) -> Result<(), xidl_jsonrpc::Error> { self.0.record_audit(a, t).await }
        async fn r#match(&self, a: String, b: String, c: String, d: String, e: String, f: String, g: String, h: String) -> Result<String, xidl_jsonrpc::Error> {
            self.0.r#match(a, b, c, d, e, f, g, h).await
        }
        #[allow(deprecated)]
        async fn read_legacy(&self, i: LegacyToken) -> Result<LegacyToken, xidl_jsonrpc::Error> { self.0.read_legacy(i).await }
        async fn stream_entries<'a>(&'a self, a: String, b: String, c: Option<i32>) -> Result<xidl_jsonrpc::stream::BoxStream<'a, LedgerEntry>, xidl_jsonrpc::Error> {
            LedgerService::stream_entries(&self.0, a, b, c).await
        }
        async fn stream_deltas<'a>(&'a self, a: String) -> Result<xidl_jsonrpc::stream::BoxStream<'a, LedgerServiceStreamDeltasResult>, xidl_jsonrpc::Error> {
            LedgerService::stream_deltas(&self.0, a).await
        }
        async fn stream_raw<'a>(&'a self, a: String) -> Result<xidl_jsonrpc::stream::BoxStream<'a, serde_json::Value>, xidl_jsonrpc::Error> {
            LedgerService::stream_raw(&self.0, a).await
        }
        async fn upload_entries<'a>(&'a self, s: xidl_jsonrpc::stream::BoxStream<'a, serde_json::Value>) -> Result<i32, xidl_jsonrpc::Error> {
            LedgerService::upload_entries(&self.0, s).await
        }
        async fn live_sync(&self, s: xidl_jsonrpc::stream::ReaderWriter<serde_json::Value, serde_json::Value>) -> Result<(), xidl_jsonrpc::Error> {
            LedgerService::live_sync(&self.0, s).await
        }
        async fn get_attribute_region(&self) -> Result<String, xidl_jsonrpc::Error> { self.0.get_attribute_region().await }
        async fn get_attribute_active_mode(&self) -> Result<String, xidl_jsonrpc::Error> { self.0.get_attribute_active_mode().await }
        async fn set_attribute_active_mode(&self, m: String) -> Result<(), xidl_jsonrpc::Error> { self.0.set_attribute_active_mode(m).await }
        async fn watch_attribute_active_mode<'a>(&'a self) -> Result<xidl_jsonrpc::stream::BoxStream<'a, String>, xidl_jsonrpc::Error> {
            LedgerService::watch_attribute_active_mode(&self.0).await
        }
    }

    let proxy_ep = "inproc://rust-jsonrpc-parity-proxy".to_string();
    let (proxy_stop_tx, proxy_stop_rx) = tokio::sync::oneshot::channel::<()>();
    let proxy_server = xidl_jsonrpc::Server::builder()
        .with_service(LedgerServiceServer::new(ProxyLedger(client.clone())))
        .with_endpoint(proxy_ep.clone())
        .build()
        .await
        .expect("build proxy server");
    let proxy_task = tokio::spawn(async move {
        proxy_server
            .serve_with_shutdown(async move {
                let _ = proxy_stop_rx.await;
            })
            .await
    });
    let downstream_client = LedgerServiceClient::builder()
        .with_endpoint(proxy_ep)
        .build()
        .await
        .expect("build downstream client");

    // Exercise `<Client as LedgerService>` trait stream forwarding for client_stream, watch_attribute, and bidi!
    let mut proxied_upload = downstream_client
        .upload_entries()
        .await
        .expect("open proxied upload");
    proxied_upload
        .write(serde_json::json!({ "line": "proxied-1" }))
        .await
        .expect("write proxied");
    assert_eq!(proxied_upload.close().await.expect("close proxied upload"), 1);
    assert_eq!(service_arc.state.lock().expect("lock").uploaded_count, 3);

    let mut proxied_watch = downstream_client
        .watch_attribute_active_mode()
        .await
        .expect("open proxied watch");
    assert_eq!(
        proxied_watch.read().await.expect("pw 1").expect("pw 1 ok"),
        "turbo"
    );
    drop(proxied_watch);

    let mut proxied_bidi = downstream_client.live_sync().await.expect("open proxied bidi");
    proxied_bidi
        .write(serde_json::json!({ "inbound": "through-proxy" }))
        .await
        .expect("proxied write");
    let proxied_reply = proxied_bidi
        .read()
        .await
        .expect("proxied item")
        .expect("proxied ok");
    assert_eq!(proxied_reply["outbound"], "ack:through-proxy");
    proxied_bidi.close().await.expect("close proxied bidi");

    drop(downstream_client);
    let _ = proxy_stop_tx.send(());
    proxy_task.await.expect("join proxy").expect("proxy ok");

    drop(client);
    drop(kw_client);
    let _ = shutdown_tx.send(());
    server_task.await.expect("join server").expect("server ok");
}
"##;
