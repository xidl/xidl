pub(crate) const HARNESS_SERVICE_SRC: &str = r##"
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use xidl_jsonrpc::futures_util::StreamExt;

use rust_jsonrpc_parity_harness::core_contract::GlobalPing;
#[allow(deprecated)]
use rust_jsonrpc_parity_harness::core_contract::LegacyToken;
use rust_jsonrpc_parity_harness::core_contract::finance::{
    BaseRecord, Currency, EmptyFault, EntryNotFound, LedgerEntry, LedgerEvent, TagList,
    TransientHint, VoidNote,
};
use rust_jsonrpc_parity_harness::core_contract::finance::v1::{
    EmptyContract, EmptyContractServer, LedgerService, LedgerServiceAdjustBalanceResult,
    LedgerServiceClient, LedgerServiceServer, LedgerServiceStreamDeltasResult, r#match,
    matchClient, matchServer,
};

#[derive(Default)]
struct State {
    mode: String,
    uploaded_count: i32,
}

struct TestLedger {
    state: Arc<Mutex<State>>,
    notify_tx: Mutex<Option<tokio::sync::mpsc::Sender<String>>>,
}

impl TestLedger {
    fn new() -> (Self, tokio::sync::mpsc::Receiver<String>) {
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let state = State {
            mode: "initial".to_string(),
            uploaded_count: 0,
        };
        (
            Self {
                state: Arc::new(Mutex::new(state)),
                notify_tx: Mutex::new(Some(tx)),
            },
            rx,
        )
    }
}

#[async_trait::async_trait]
impl LedgerService for TestLedger {
    async fn ping(&self) -> Result<GlobalPing, xidl_jsonrpc::Error> {
        Ok(GlobalPing {
            nonce: "pong-2024".to_string(),
        })
    }

    async fn get_entry(
        &self,
        entry_id: String,
        include_memo: Option<bool>,
    ) -> Result<LedgerEntry, xidl_jsonrpc::Error> {
        match entry_id.as_str() {
            "missing" => Err(EntryNotFound {
                entry_id,
                hint: Some("check archive".to_string()),
            }
            .into()),
            "transient" => Err(TransientHint {
                retry_after: Some("5s".to_string()),
            }
            .into()),
            "empty-fault" => Err(EmptyFault {}.into()),
            _ => Ok(LedgerEntry {
                base: BaseRecord { id: entry_id },
                cents: 2500,
                currency: Currency::USD,
                memo: include_memo.unwrap_or(false).then(|| "settled".to_string()),
                tag_hint: "vip".parse().expect("bounded string"),
            }),
        }
    }

    async fn adjust_balance(
        &self,
        account_id: String,
        delta_cents: i32,
    ) -> Result<LedgerServiceAdjustBalanceResult, xidl_jsonrpc::Error> {
        Ok(LedgerServiceAdjustBalanceResult {
            r#return: 10_000 + delta_cents,
            delta_cents,
            receipt_id: format!("rcpt-{account_id}"),
            audit_note: (delta_cents < 0).then(|| "debit".to_string()),
        })
    }

    async fn single_out_only(
        &self,
        seed: String,
    ) -> Result<Option<String>, xidl_jsonrpc::Error> {
        Ok((!seed.is_empty()).then(|| format!("tok-{seed}")))
    }

    async fn publish_event(&self, event: LedgerEvent) -> Result<(), xidl_jsonrpc::Error> {
        let label = if event.is_posted() {
            format!("posted:{}", event.as_posted().base.id)
        } else {
            format!("voided:{}", event.as_voided().reason)
        };
        if let Some(tx) = self.notify_tx.lock().expect("lock").as_ref() {
            let _ = tx.try_send(label);
        }
        Ok(())
    }

    async fn record_audit(
        &self,
        actor: String,
        tags: TagList,
    ) -> Result<(), xidl_jsonrpc::Error> {
        let vec_tags: Vec<String> = tags.into();
        if let Some(tx) = self.notify_tx.lock().expect("lock").as_ref() {
            let _ = tx.try_send(format!("audit:{actor}:{}", vec_tags.join(",")));
        }
        Ok(())
    }

    async fn r#match(
        &self,
        r#type: String,
        r#gen: String,
        self_: String,
        super_: String,
        crate_: String,
        params: String,
        io: String,
        endpoint: String,
    ) -> Result<String, xidl_jsonrpc::Error> {
        Ok([r#type, r#gen, self_, super_, crate_, params, io, endpoint].join("|"))
    }

    #[allow(deprecated)]
    async fn read_legacy(
        &self,
        input: LegacyToken,
    ) -> Result<LegacyToken, xidl_jsonrpc::Error> {
        Ok(LegacyToken {
            raw: format!("legacy:{}", input.raw),
        })
    }

    async fn stream_entries<'a>(
        &'a self,
        io: String,
        endpoint: String,
        limit: Option<i32>,
    ) -> Result<xidl_jsonrpc::stream::BoxStream<'a, LedgerEntry>, xidl_jsonrpc::Error> {
        let count = limit.unwrap_or(2);
        Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
            for idx in 0..count {
                yield LedgerEntry {
                    base: BaseRecord {
                        id: format!("{io}:{endpoint}:{idx}"),
                    },
                    cents: idx * 100,
                    currency: Currency::CNY,
                    memo: None,
                    tag_hint: "ok".parse().expect("bounded"),
                };
            }
        }))
    }

    async fn stream_deltas<'a>(
        &'a self,
        account_id: String,
    ) -> Result<
        xidl_jsonrpc::stream::BoxStream<'a, LedgerServiceStreamDeltasResult>,
        xidl_jsonrpc::Error,
    > {
        if account_id == "denied" {
            return Err(EntryNotFound {
                entry_id: account_id,
                hint: None,
            }
            .into());
        }
        Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
            yield LedgerServiceStreamDeltasResult { delta_cents: 50 };
            yield LedgerServiceStreamDeltasResult { delta_cents: -20 };
        }))
    }

    async fn stream_raw<'a>(
        &'a self,
        topic: String,
    ) -> Result<xidl_jsonrpc::stream::BoxStream<'a, serde_json::Value>, xidl_jsonrpc::Error> {
        Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
            yield serde_json::json!({ "topic": topic, "seq": 1 });
        }))
    }

    async fn upload_entries<'a>(
        &'a self,
        mut stream: xidl_jsonrpc::stream::BoxStream<'a, serde_json::Value>,
    ) -> Result<i32, xidl_jsonrpc::Error> {
        let mut count = 0i32;
        while let Some(item) = stream.next().await {
            let val = item?;
            if val.get("abort").and_then(serde_json::Value::as_bool) == Some(true) {
                return Err(EmptyFault {}.into());
            }
            count += 1;
        }
        {
            let mut guard = self.state.lock().expect("lock");
            guard.uploaded_count += count;
        }
        Ok(count)
    }

    async fn live_sync(
        &self,
        mut stream: xidl_jsonrpc::stream::ReaderWriter<serde_json::Value, serde_json::Value>,
    ) -> Result<(), xidl_jsonrpc::Error> {
        while let Some(item) = stream.read().await {
            let value = item?;
            let text = value
                .get("inbound")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            stream
                .write(serde_json::json!({ "outbound": format!("ack:{text}") }))
                .await?;
        }
        Ok(())
    }

    async fn get_attribute_region(&self) -> Result<String, xidl_jsonrpc::Error> {
        Ok("ap-east".to_string())
    }

    async fn get_attribute_active_mode(&self) -> Result<String, xidl_jsonrpc::Error> {
        Ok(self.state.lock().expect("lock").mode.clone())
    }

    async fn set_attribute_active_mode(&self, active_mode: String) -> Result<(), xidl_jsonrpc::Error> {
        self.state.lock().expect("lock").mode = active_mode;
        Ok(())
    }

    async fn watch_attribute_active_mode<'a>(
        &'a self,
    ) -> Result<xidl_jsonrpc::stream::BoxStream<'a, String>, xidl_jsonrpc::Error> {
        let current = self.state.lock().expect("lock").mode.clone();
        Ok(xidl_jsonrpc::stream::boxed(async_stream::try_stream! {
            yield current;
            yield "updated".to_string();
        }))
    }
}

struct EmptyImpl;
#[async_trait::async_trait]
impl EmptyContract for EmptyImpl {}

struct KeywordSvc;
#[async_trait::async_trait]
impl r#match for KeywordSvc {
    async fn r#gen(&self, r#type: String) -> Result<String, xidl_jsonrpc::Error> {
        Ok(format!("kw:{type}"))
    }
}

async fn send_raw_ndjson(endpoint: &str, line: &str) -> Option<serde_json::Value> {
    let stream = xidl_jsonrpc::connect(endpoint).await.expect("connect raw");
    let (read_half, mut write_half) = tokio::io::split(stream);
    write_half
        .write_all(format!("{line}\n").as_bytes())
        .await
        .expect("write raw line");
    write_half.shutdown().await.expect("shutdown write");
    let mut reader = BufReader::new(read_half);
    let mut out = String::new();
    let n = reader.read_line(&mut out).await.expect("read raw line");
    if n == 0 || out.trim().is_empty() {
        None
    } else {
        Some(serde_json::from_str(out.trim()).expect("parse raw response json"))
    }
}

"##;
