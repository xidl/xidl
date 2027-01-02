use crate::{Error, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// JSON-RPC protocol version emitted by this crate.
pub(crate) const JSONRPC_VERSION: &str = "2.0";

/// A JSON-RPC request ready to be serialized onto a transport.
#[derive(Serialize)]
pub(crate) struct RpcRequest<'a, P> {
    pub(crate) jsonrpc: &'static str,
    pub(crate) id: u64,
    pub(crate) method: &'a str,
    pub(crate) params: P,
}

/// A JSON-RPC notification without a request identifier.
#[derive(Serialize)]
pub(crate) struct RpcNotification<'a, P> {
    pub(crate) jsonrpc: &'static str,
    pub(crate) method: &'a str,
    pub(crate) params: P,
}

/// A JSON-RPC response as received from a peer.
#[derive(Serialize, Deserialize)]
pub(crate) struct RpcResponse {
    pub(crate) jsonrpc: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_value")]
    pub(crate) id: Option<Value>,
    #[serde(default, deserialize_with = "deserialize_present_value")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) result: Option<Value>,
    #[serde(default, deserialize_with = "deserialize_present_error")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<RpcError>,
}

/// Deserializes a present JSON value, preserving an explicit `null`.
fn deserialize_present_value<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

/// Deserializes a present JSON-RPC error object, rejecting an explicit `null`.
fn deserialize_present_error<'de, D>(deserializer: D) -> Result<Option<RpcError>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    RpcError::deserialize(deserializer).map(Some)
}

impl RpcResponse {
    /// Returns whether `id` is a valid JSON-RPC 2.0 identifier (`string | number | null`).
    pub(crate) fn is_valid_id(id: &Value) -> bool {
        id.is_null() || id.is_string() || id.is_number()
    }

    /// Verifies JSON-RPC 2.0 version, required `id`, and result/error exclusivity.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.jsonrpc.as_deref() != Some(JSONRPC_VERSION) {
            return Err(Error::Protocol("invalid JSON-RPC response version"));
        }
        match self.id.as_ref() {
            Some(id) if Self::is_valid_id(id) => {}
            Some(_) => return Err(Error::Protocol("invalid JSON-RPC response id")),
            None => return Err(Error::Protocol("missing JSON-RPC response id")),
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
#[derive(Serialize, Deserialize)]
pub(crate) struct RpcError {
    pub(crate) code: i64,
    pub(crate) message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) data: Option<Value>,
}

impl RpcError {
    /// Maps a wire-level framing or protocol error into a JSON-RPC error object.
    pub(crate) fn from_wire_error(error: Error) -> Self {
        match error {
            Error::Rpc {
                code,
                message,
                data,
            } => Self {
                code: code.code(),
                message,
                data,
            },
            Error::Json(err) => Self {
                code: ErrorCode::ParseError.code(),
                message: err.to_string(),
                data: None,
            },
            Error::Msgpack(message) => Self {
                code: ErrorCode::ParseError.code(),
                message,
                data: None,
            },
            Error::FrameTooLarge { .. } => Self {
                code: ErrorCode::ParseError.code(),
                message: error.to_string(),
                data: None,
            },
            Error::Protocol(message) => Self {
                code: ErrorCode::InvalidRequest.code(),
                message: message.to_string(),
                data: None,
            },
            Error::RequestTimeout => Self {
                code: ErrorCode::ServerError.code(),
                message: "internal server error".to_string(),
                data: None,
            },
            Error::Io(_) => Self {
                code: ErrorCode::InternalError.code(),
                message: "internal server error".to_string(),
                data: None,
            },
        }
    }

    /// Maps a handler-level error into a JSON-RPC error object without misclassifying
    /// internal failures as wire parse or invalid-request errors.
    pub(crate) fn from_handler_error(error: Error) -> Self {
        match error {
            Error::Rpc {
                code,
                message,
                data,
            } => Self {
                code: code.code(),
                message,
                data,
            },
            Error::RequestTimeout => Self {
                code: ErrorCode::ServerError.code(),
                message: "internal server error".to_string(),
                data: None,
            },
            Error::Json(_)
            | Error::Msgpack(_)
            | Error::FrameTooLarge { .. }
            | Error::Protocol(_)
            | Error::Io(_) => Self {
                code: ErrorCode::InternalError.code(),
                message: "internal server error".to_string(),
                data: None,
            },
        }
    }
}
