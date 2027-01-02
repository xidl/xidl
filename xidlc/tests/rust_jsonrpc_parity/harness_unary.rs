pub(crate) const HARNESS_UNARY_SRC: &str = r##"
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_to_end_wire_protocol_parity() {
    let (service, mut notify_rx) = TestLedger::new();
    let server_wrapper = LedgerServiceServer::new(service);
    // Server<T> must implement Clone even when T is !Clone, and expose inner()/into_inner().
    let cloned_server = server_wrapper.clone();
    assert!(Arc::ptr_eq(server_wrapper.inner(), cloned_server.inner()));
    let service_arc = cloned_server.into_inner();
    assert!(Arc::ptr_eq(server_wrapper.inner(), &service_arc));

    assert!(matches!(
        LedgerServiceClient::builder().build().await,
        Err(xidl_jsonrpc::Error::Protocol("missing endpoint"))
    ));

    let empty_server = EmptyContractServer::new(EmptyImpl);
    let kw_server = matchServer::new(KeywordSvc);

    let endpoint = "inproc://rust-jsonrpc-parity-suite".to_string();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = xidl_jsonrpc::Server::builder()
        .with_service(server_wrapper)
        .with_service(empty_server)
        .with_service(kw_server)
        .with_endpoint(endpoint.clone())
        .build()
        .await
        .expect("build server");
    let server_task = tokio::spawn(async move {
        server
            .serve_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let client = LedgerServiceClient::builder()
        .with_endpoint(endpoint.clone())
        .build()
        .await
        .expect("build client");
    let kw_client = matchClient::builder()
        .with_endpoint(endpoint.clone())
        .build()
        .await
        .expect("build keyword client");

    // 1. 0-param, 1-param, @optional params, single-output, and multi-output (inout + out).
    let ping = client.ping().await.expect("ping");
    assert_eq!(ping.nonce, "pong-2024");

    let entry_no_memo = client
        .get_entry("e-1".to_string(), None)
        .await
        .expect("get_entry without memo");
    assert_eq!(entry_no_memo.base.id, "e-1");
    assert_eq!(entry_no_memo.memo, None);

    let entry_with_memo = client
        .get_entry("e-2".to_string(), Some(true))
        .await
        .expect("get_entry with memo");
    assert_eq!(entry_with_memo.memo.as_deref(), Some("settled"));

    let adj_neg = client
        .adjust_balance("acc-9".to_string(), -250)
        .await
        .expect("adjust_balance negative");
    assert_eq!(adj_neg.r#return, 9_750);
    assert_eq!(adj_neg.delta_cents, -250);
    assert_eq!(adj_neg.receipt_id, "rcpt-acc-9");
    assert_eq!(adj_neg.audit_note.as_deref(), Some("debit"));

    let adj_pos = client
        .adjust_balance("acc-9".to_string(), 500)
        .await
        .expect("adjust_balance positive");
    assert_eq!(adj_pos.r#return, 10_500);
    assert_eq!(adj_pos.audit_note, None);

    assert_eq!(
        client.single_out_only(String::new()).await.expect("empty single out"),
        None
    );
    assert_eq!(
        client.single_out_only("abc".to_string()).await.expect("some single out"),
        Some("tok-abc".to_string())
    );

    #[allow(deprecated)]
    let legacy_raw = client
        .read_legacy(LegacyToken { raw: "v0".to_string() })
        .await
        .expect("deprecated read_legacy")
        .raw;
    assert_eq!(legacy_raw, "legacy:v0");

    // 2. Keyword escaping (including Edition 2024 `gen`, `self`, `super`, `crate`) and @name override.
    let echoed = client
        .r#match(
            "t".into(),
            "g".into(),
            "s1".into(),
            "s2".into(),
            "c".into(),
            "p".into(),
            "i".into(),
            "e".into(),
        )
        .await
        .expect("keyword + custom @name call");
    assert_eq!(echoed, "t|g|s1|s2|c|p|i|e");
    assert_eq!(
        kw_client.r#gen("edition2024".to_string()).await.expect("kw interface"),
        "kw:edition2024"
    );

    // Asymmetrically verify raw wire call to `@name("ledger.customEcho")` with unescaped keyword keys.
    let raw_custom_echo = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","id":98,"method":"ledger.customEcho","params":{"type":"t","gen":"g","self":"s1","super":"s2","crate":"c","params":"p","io":"i","endpoint":"e"}}"#,
    )
    .await
    .expect("raw customEcho response");
    assert_eq!(raw_custom_echo["jsonrpc"], "2.0");
    assert_eq!(raw_custom_echo["id"], 98);
    assert!(raw_custom_echo.get("error").is_none());
    assert_eq!(raw_custom_echo["result"]["return"], "t|g|s1|s2|c|p|i|e");

    // Verify parameter `@name("entryId")` wire key on `get_entry`.
    let raw_entry = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","id":99,"method":"finance.v1.LedgerService.get_entry","params":{"entryId":"raw-1"}}"#,
    )
    .await
    .expect("raw entry response");
    assert_eq!(raw_entry["jsonrpc"], "2.0");
    assert_eq!(raw_entry["id"], 99);
    assert!(raw_entry.get("error").is_none(), "result/error exclusivity");
    assert_eq!(raw_entry["result"]["return"]["id"], "raw-1");

    // 3. Notifications (@oneway and @notification): verify client sends NO `id` on wire
    //    and stream methods on stream-constructed clients fail cleanly without an endpoint.
    let (client_duplex, mut spy_duplex) = tokio::io::duplex(4096);
    let spy_client = LedgerServiceClient::new(client_duplex);
    assert!(matches!(
        spy_client.watch_attribute_active_mode().await,
        Err(xidl_jsonrpc::Error::Protocol("missing endpoint for stream method"))
    ));
    spy_client
        .publish_event(LedgerEvent::new_posted(entry_no_memo.clone()))
        .await
        .expect("spy publish_event notification");
    let mut spy_reader = BufReader::new(&mut spy_duplex);
    let mut raw_notification_line = String::new();
    spy_reader
        .read_line(&mut raw_notification_line)
        .await
        .expect("read spy frame");
    let notif_json: serde_json::Value =
        serde_json::from_str(raw_notification_line.trim()).expect("parse spy notification");
    assert_eq!(notif_json["jsonrpc"], "2.0");
    assert_eq!(notif_json["method"], "finance.v1.LedgerService.publish_event");
    assert!(
        notif_json.get("id").is_none(),
        "@oneway notification frame MUST NOT carry `id`: {notif_json}"
    );

    // End-to-end server delivery for @oneway (both union variants) and @notification!
    client
        .publish_event(LedgerEvent::new_voided(VoidNote {
            reason: "dup".to_string(),
        }))
        .await
        .expect("publish_event voided e2e");
    let ev1 = tokio::time::timeout(std::time::Duration::from_secs(2), notify_rx.recv())
        .await
        .expect("ev1 timeout")
        .expect("ev1");
    assert_eq!(ev1, "voided:dup");

    let tags: TagList = vec!["k1".to_string(), "k2".to_string()]
        .try_into()
        .expect("bounded tags");
    client
        .record_audit("alice".to_string(), tags)
        .await
        .expect("record_audit e2e");
    let ev2 = tokio::time::timeout(std::time::Duration::from_secs(2), notify_rx.recv())
        .await
        .expect("ev2 timeout")
        .expect("ev2");
    assert_eq!(ev2, "audit:alice:k1,k2");

    // Verify raw notification to server returns NO response frame on wire AND dispatches handler.
    let raw_notif_resp = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","method":"finance.v1.LedgerService.record_audit","params":{"actor":"bob","tags":["raw"]}}"#,
    )
    .await;
    assert!(
        raw_notif_resp.is_none(),
        "server MUST NOT reply to JSON-RPC notification without id"
    );
    let ev3 = tokio::time::timeout(std::time::Duration::from_secs(2), notify_rx.recv())
        .await
        .expect("ev3 timeout")
        .expect("ev3");
    assert_eq!(ev3, "audit:bob:raw");

    // 4. JSON-RPC 2.0 standard error codes (-32700..-32602), positional params rejection,
    //    bounded-type validation, result/error exclusivity, and custom IDL exception decoding!
    let parse_err = send_raw_ndjson(&endpoint, "{broken-json")
        .await
        .expect("parse error response");
    assert_eq!(parse_err["error"]["code"], -32700);
    assert!(parse_err.get("result").is_none());

    let invalid_req = send_raw_ndjson(&endpoint, r#"{"jsonrpc":"1.0","id":1,"method":"x"}"#)
        .await
        .expect("invalid request response");
    assert_eq!(invalid_req["error"]["code"], -32600);
    assert!(invalid_req.get("result").is_none());

    let not_found = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","id":2,"method":"finance.v1.LedgerService.unknown","params":{}}"#,
    )
    .await
    .expect("method not found response");
    assert_eq!(not_found["error"]["code"], -32601);
    assert!(not_found.get("result").is_none());

    // Positional array `params` MUST be rejected with -32602 on both unary and @server_stream!
    let positional_err = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","id":3,"method":"finance.v1.LedgerService.get_entry","params":["e-1",true]}"#,
    )
    .await
    .expect("positional params error response");
    assert_eq!(positional_err["error"]["code"], -32602);
    assert_eq!(
        positional_err["error"]["message"],
        "expected named parameter object"
    );
    assert!(positional_err.get("result").is_none());

    let stream_positional_err = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","id":4,"method":"finance.v1.LedgerService.stream_deltas","params":["acc-1"]}"#,
    )
    .await
    .expect("stream positional params error response");
    assert_eq!(stream_positional_err["error"]["code"], -32602);
    assert_eq!(
        stream_positional_err["error"]["message"],
        "expected named parameter object"
    );

    let bound_err = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","id":5,"method":"finance.v1.LedgerService.record_audit","params":{"actor":"eve","tags":["1","2","3","4","5"]}}"#,
    )
    .await
    .expect("bounded TagList rejection");
    assert_eq!(bound_err["error"]["code"], -32602);

    // Raw wire JSON inspection of custom exception (-32000, ERROR_NAME, structured `data`).
    let raw_exc = send_raw_ndjson(
        &endpoint,
        r#"{"jsonrpc":"2.0","id":6,"method":"finance.v1.LedgerService.get_entry","params":{"entryId":"missing"}}"#,
    )
    .await
    .expect("raw exception response");
    assert_eq!(raw_exc["error"]["code"], -32000);
    assert_eq!(raw_exc["error"]["message"], "EntryNotFound");
    assert_eq!(raw_exc["error"]["data"]["entry_id"], "missing");
    assert_eq!(raw_exc["error"]["data"]["hint"], "check archive");
    assert!(raw_exc.get("result").is_none());

    let missing_err = client
        .get_entry("missing".to_string(), None)
        .await
        .expect_err("expected EntryNotFound");
    assert_eq!(
        missing_err.rpc_code(),
        Some(xidl_jsonrpc::ErrorCode::ServerError)
    );
    assert_eq!(EmptyFault::from_rpc_error(&missing_err), None);
    assert_eq!(TransientHint::from_rpc_error(&missing_err), None);
    let decoded_missing =
        EntryNotFound::try_from(&missing_err).expect("decode EntryNotFound by ref");
    assert_eq!(decoded_missing.entry_id, "missing");
    assert_eq!(decoded_missing.hint.as_deref(), Some("check archive"));
    assert!(EntryNotFound::try_from(xidl_jsonrpc::Error::Protocol("nope")).is_err());

    let transient_err = client
        .get_entry("transient".to_string(), None)
        .await
        .expect_err("expected TransientHint");
    let decoded_transient: TransientHint =
        transient_err.try_into().expect("decode TransientHint by value");
    assert_eq!(decoded_transient.retry_after.as_deref(), Some("5s"));

    let none_hint = TransientHint { retry_after: None };
    assert_eq!(
        TransientHint::from_rpc_error(&none_hint.to_rpc_error()),
        Some(none_hint)
    );
    let custom_hint = TransientHint {
        retry_after: Some("10s".to_string()),
    }
    .to_rpc_error_with(-32050, "rate-limited");
    assert_eq!(
        TransientHint::from_rpc_error(&custom_hint).and_then(|h| h.retry_after),
        Some("10s".to_string())
    );

    let empty_fault_err = client
        .get_entry("empty-fault".to_string(), None)
        .await
        .expect_err("expected EmptyFault");
    assert_eq!(EmptyFault::from_rpc_error(&empty_fault_err), Some(EmptyFault {}));

"##;
