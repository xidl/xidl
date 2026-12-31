use crate::{Error, ErrorCode, JSONRPC_VERSION, RpcError};
use serde_json::Value;
use tokio::task::AbortHandle;

/// Aborts an auxiliary background task when its owning task is dropped or cancelled.
pub(super) struct AbortOnDrop(pub(super) AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Encodes and detects terminal stream error frames sent after handshake acknowledgement.
pub(super) struct StreamErrorFrame;

impl StreamErrorFrame {
    pub(super) fn encode(error: Error) -> Value {
        let rpc_error = RpcError::from_handler_error(error);
        let mut error_obj = serde_json::Map::new();
        error_obj.insert("code".to_string(), Value::from(rpc_error.code));
        error_obj.insert("message".to_string(), Value::from(rpc_error.message));
        if let Some(data) = rpc_error.data {
            error_obj.insert("data".to_string(), data);
        }
        let mut frame = serde_json::Map::new();
        frame.insert("jsonrpc".to_string(), Value::from(JSONRPC_VERSION));
        frame.insert("id".to_string(), Value::Null);
        frame.insert("error".to_string(), Value::Object(error_obj));
        Value::Object(frame)
    }

    pub(super) fn decode(value: &Value) -> Option<Error> {
        let map = value.as_object()?;
        if map.get("jsonrpc").and_then(Value::as_str) != Some(JSONRPC_VERSION) {
            return None;
        }
        if map.get("result").is_some() {
            return None;
        }
        if !map.get("id").is_none_or(Value::is_null) {
            return None;
        }
        let error_value = map.get("error")?;
        if !error_value.is_object() {
            return None;
        }
        let rpc_error: RpcError = serde_json::from_value(error_value.clone()).ok()?;
        Some(Error::Rpc {
            code: ErrorCode::from(rpc_error.code),
            message: rpc_error.message,
            data: rpc_error.data,
        })
    }
}
