use crate::{Error, JSONRPC_VERSION, RpcError, RpcResponse};
use serde_json::Value;

pub(super) struct ResponseCodec;

impl ResponseCodec {
    pub(super) fn success(id: Option<Value>, result: Value) -> RpcResponse {
        RpcResponse {
            jsonrpc: Some(JSONRPC_VERSION.to_string()),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub(super) fn wire_error(id: Option<Value>, error: Error) -> RpcResponse {
        RpcResponse {
            jsonrpc: Some(JSONRPC_VERSION.to_string()),
            id,
            result: None,
            error: Some(RpcError::from_wire_error(error)),
        }
    }

    pub(super) fn handler_error(id: Option<Value>, error: Error) -> RpcResponse {
        RpcResponse {
            jsonrpc: Some(JSONRPC_VERSION.to_string()),
            id,
            result: None,
            error: Some(RpcError::from_handler_error(error)),
        }
    }
}
