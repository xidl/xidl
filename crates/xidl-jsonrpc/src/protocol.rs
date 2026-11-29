#[cfg(feature = "tokio")]
use crate::{Error, ErrorCode};
#[cfg(feature = "tokio")]
use serde::{Deserialize, Serialize};
#[cfg(feature = "tokio")]
use serde_json::Value;

/// JSON-RPC protocol version emitted by this crate.
#[cfg(feature = "tokio")]
pub(crate) const JSONRPC_VERSION: &str = "2.0";

/// Payload representation used by message-oriented transports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameKind {
    /// UTF-8 text, used by JSON transports.
    Text,
    /// Opaque bytes, used by MessagePack transports.
    Binary,
}

/// A JSON-RPC request ready to be serialized onto a transport.
#[cfg(feature = "tokio")]
#[derive(Serialize)]
pub(crate) struct RpcRequest<'a, P> {
    pub(crate) jsonrpc: &'static str,
    pub(crate) id: u64,
    pub(crate) method: &'a str,
    pub(crate) params: P,
}

/// A JSON-RPC response as received from a peer.
#[cfg(feature = "tokio")]
#[derive(Serialize, Deserialize)]
pub(crate) struct RpcResponse {
    pub(crate) jsonrpc: Option<String>,
    pub(crate) id: Option<Value>,
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<RpcError>,
}

/// Deserializes a present JSON value, preserving an explicit `null`.
#[cfg(feature = "tokio")]
fn deserialize_present_value<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

#[cfg(feature = "tokio")]
impl RpcResponse {
    /// Verifies JSON-RPC 2.0 version and result/error exclusivity.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.jsonrpc.as_deref() != Some(JSONRPC_VERSION) {
            return Err(Error::Protocol("invalid JSON-RPC response version"));
        }
        match (self.result.is_some(), self.error.is_some()) {
            (true, false) | (false, true) => Ok(()),
            _ => Err(Error::Protocol(
                "JSON-RPC response must contain exactly one result or error",
            )),
        }
    }

    /// Validates this response and converts it into its result value.
    pub(crate) fn into_result(self) -> Result<Value, Error> {
        self.validate()?;
        if let Some(error) = self.error {
            return Err(Error::Rpc {
                code: ErrorCode::from(error.code),
                message: error.message,
                data: error.data,
            });
        }
        Ok(self.result.unwrap_or(Value::Null))
    }
}

/// A JSON-RPC error object carried by a response.
#[cfg(feature = "tokio")]
#[derive(Serialize, Deserialize)]
pub(crate) struct RpcError {
    pub(crate) code: i64,
    pub(crate) message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) data: Option<Value>,
}
