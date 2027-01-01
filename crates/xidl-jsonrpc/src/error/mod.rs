#[cfg(test)]
mod test;

use serde_json::Value;

/// Standard and custom JSON-RPC error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// Invalid JSON was received by the server.
    ParseError,
    /// The JSON sent is not a valid request object.
    InvalidRequest,
    /// The requested method does not exist.
    MethodNotFound,
    /// Method parameters are invalid.
    InvalidParams,
    /// Internal server error.
    InternalError,
    /// Generic server-defined error.
    ServerError,
    /// A JSON-RPC error code outside the reserved range.
    Custom(i64),
}

impl ErrorCode {
    /// Returns the numeric JSON-RPC error code.
    pub fn code(self) -> i64 {
        match self {
            Self::ParseError => -32700,
            Self::InvalidRequest => -32600,
            Self::MethodNotFound => -32601,
            Self::InvalidParams => -32602,
            Self::InternalError => -32603,
            Self::ServerError => -32000,
            Self::Custom(code) => code,
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code())
    }
}

/// Maps a raw JSON-RPC error code onto the closest known variant.
impl From<i64> for ErrorCode {
    fn from(code: i64) -> Self {
        match code {
            -32700 => Self::ParseError,
            -32600 => Self::InvalidRequest,
            -32601 => Self::MethodNotFound,
            -32602 => Self::InvalidParams,
            -32603 => Self::InternalError,
            -32000 => Self::ServerError,
            other => Self::Custom(other),
        }
    }
}

/// Error type returned by clients, servers, and transports.
#[derive(Debug)]
pub enum Error {
    /// An underlying I/O operation failed.
    Io(std::io::Error),
    /// JSON serialization or deserialization failed.
    Json(serde_json::Error),
    /// MessagePack serialization or deserialization failed.
    Msgpack(String),
    /// Indicates a wire frame exceeded the configured maximum length.
    FrameTooLarge { max: usize, framing: &'static str },
    /// A JSON-RPC error returned by the peer.
    Rpc {
        code: ErrorCode,
        message: String,
        data: Option<Value>,
    },
    /// A request did not receive a response before its deadline.
    RequestTimeout,
    /// A JSON-RPC protocol contract was violated.
    Protocol(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "io error: {err}"),
            Self::Json(err) => write!(f, "json error: {err}"),
            Self::Msgpack(message) => write!(f, "msgpack error: {message}"),
            Self::FrameTooLarge { max, framing } => {
                write!(f, "frame exceeds maximum length {max} bytes ({framing})")
            }
            Self::Rpc { code, message, .. } => write!(f, "rpc error {code}: {message}"),
            Self::RequestTimeout => f.write_str("rpc request timed out"),
            Self::Protocol(message) => write!(f, "protocol error: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Json(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for Error {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

#[cfg(feature = "msgpack")]
impl From<rmp_serde::encode::Error> for Error {
    fn from(err: rmp_serde::encode::Error) -> Self {
        Self::Msgpack(err.to_string())
    }
}

#[cfg(feature = "msgpack")]
impl From<rmp_serde::decode::Error> for Error {
    fn from(err: rmp_serde::decode::Error) -> Self {
        Self::Msgpack(err.to_string())
    }
}

impl Error {
    /// Creates a method-not-found error for `method`.
    pub fn method_not_found(method: &str) -> Self {
        Self::Rpc {
            code: ErrorCode::MethodNotFound,
            message: format!("method not found: {method}"),
            data: None,
        }
    }

    /// Creates an invalid-params error with `message`.
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::Rpc {
            code: ErrorCode::InvalidParams,
            message: message.into(),
            data: None,
        }
    }

    /// Creates an internal-error JSON-RPC error with `message`.
    pub fn internal_error(message: impl Into<String>) -> Self {
        Self::Rpc {
            code: ErrorCode::InternalError,
            message: message.into(),
            data: None,
        }
    }

    /// Creates a JSON-RPC error with a numeric `code`, `message`, and optional `data`.
    pub fn custom(code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self::Rpc {
            code: ErrorCode::from(code),
            message: message.into(),
            data,
        }
    }

    /// Returns the JSON-RPC error code when this error is an [`Error::Rpc`].
    pub fn rpc_code(&self) -> Option<ErrorCode> {
        match self {
            Self::Rpc { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Returns whether this error represents a request or I/O timeout.
    pub fn is_timeout(&self) -> bool {
        matches!(self, Self::RequestTimeout)
            || matches!(self, Self::Io(err) if err.kind() == std::io::ErrorKind::TimedOut)
    }

    /// Returns whether this error is a method-not-found error.
    pub fn is_method_not_found(&self) -> bool {
        matches!(
            self,
            Error::Rpc {
                code: ErrorCode::MethodNotFound,
                ..
            }
        )
    }

    #[cfg(feature = "tokio")]
    pub(crate) fn clone_for_broadcast(&self) -> Self {
        match self {
            Self::Io(err) => Self::Io(std::io::Error::new(err.kind(), err.to_string())),
            Self::Json(err) => Self::Json(serde::de::Error::custom(err.to_string())),
            Self::Msgpack(message) => Self::Msgpack(message.clone()),
            Self::FrameTooLarge { max, framing } => Self::FrameTooLarge { max: *max, framing },
            Self::Rpc {
                code,
                message,
                data,
            } => Self::Rpc {
                code: *code,
                message: message.clone(),
                data: data.clone(),
            },
            Self::RequestTimeout => Self::RequestTimeout,
            Self::Protocol(message) => Self::Protocol(message),
        }
    }
}
