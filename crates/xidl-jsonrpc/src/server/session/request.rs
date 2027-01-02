use crate::JSONRPC_VERSION;
use serde_json::Value;

/// A parsed JSON-RPC request with the id separated from the payload.
pub(super) struct ParsedRequest {
    pub(super) id: Option<Value>,
    pub(super) method: String,
    pub(super) params: Value,
}

/// A request that failed structural validation.
pub(super) struct InvalidRequest {
    pub(super) id: Option<Value>,
    pub(super) reason: &'static str,
}

/// Validates and extracts JSON-RPC 2.0 request objects from decoded wire values.
pub(super) struct RequestParser;

impl RequestParser {
    pub(super) fn parse(value: Value) -> Result<ParsedRequest, InvalidRequest> {
        let Value::Object(mut map) = value else {
            return Err(InvalidRequest {
                id: None,
                reason: "request must be an object",
            });
        };
        if let Some(id) = map.get("id")
            && !Self::is_valid_id(id)
        {
            return Err(InvalidRequest {
                id: None,
                reason: "invalid request id",
            });
        }
        let version_ok = map
            .get("jsonrpc")
            .is_some_and(|value| value.as_str() == Some(JSONRPC_VERSION));
        if !version_ok {
            return Err(InvalidRequest {
                id: Self::valid_echo_id(&map),
                reason: "missing or invalid jsonrpc version",
            });
        }
        let method = match map.remove("method") {
            Some(Value::String(method)) => method,
            Some(_) => {
                return Err(InvalidRequest {
                    id: Self::valid_echo_id(&map),
                    reason: "invalid method",
                });
            }
            None => {
                return Err(InvalidRequest {
                    id: Self::valid_echo_id(&map),
                    reason: "missing method",
                });
            }
        };
        let id = map.remove("id");
        let params = map.remove("params").unwrap_or(Value::Null);
        Ok(ParsedRequest { id, method, params })
    }

    fn is_valid_id(value: &Value) -> bool {
        value.is_null() || value.is_string() || value.is_number()
    }

    fn valid_echo_id(map: &serde_json::Map<String, Value>) -> Option<Value> {
        map.get("id")
            .filter(|value| Self::is_valid_id(value))
            .cloned()
    }
}
