use super::{Handler, MultiHandler};
use crate::Error;
use serde_json::Value;
use std::sync::Arc;

struct UnaryOnly;

#[async_trait::async_trait]
impl Handler for UnaryOnly {
    async fn handle(&self, method: &str, _params: Value) -> Result<Value, Error> {
        Err(Error::method_not_found(method))
    }
}

struct BidiOnly;

#[async_trait::async_trait]
impl Handler for BidiOnly {
    async fn handle(&self, method: &str, _params: Value) -> Result<Value, Error> {
        Err(Error::method_not_found(method))
    }

    fn accepts_bidi(&self, method: &str) -> bool {
        method == "bidi"
    }

    async fn handle_bidi(
        &self,
        _method: &str,
        _params: Value,
        stream: crate::stream::ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        stream.cancel().await
    }
}

#[tokio::test]
async fn default_and_arc_handler_paths_are_covered() {
    let handler = UnaryOnly;
    assert!(!handler.accepts_bidi("missing"));
    let (_client, server) = tokio::io::duplex(64);
    let err = handler
        .handle_bidi(
            "missing",
            Value::Null,
            crate::stream::open_bidi_server(server),
        )
        .await
        .unwrap_err();
    assert!(err.is_method_not_found());

    let arc = Arc::new(BidiOnly);
    let (_client, server) = tokio::io::duplex(64);
    arc.handle("other", Value::Null).await.unwrap_err();
    arc.handle_bidi("bidi", Value::Null, crate::stream::open_bidi_server(server))
        .await
        .unwrap();
}

#[tokio::test]
async fn unary_handle_and_accepts_bidi_paths_are_covered() {
    let handler = UnaryOnly;
    let err = handler.handle("missing", Value::Null).await.unwrap_err();
    assert!(err.is_method_not_found());
    handler
        .validate_bidi("missing", &Value::Null)
        .await
        .unwrap();

    let arc = Arc::new(BidiOnly);
    assert!(arc.accepts_bidi("bidi"));
    assert!(!arc.accepts_bidi("other"));
    arc.validate_bidi("bidi", &Value::Null).await.unwrap();
}

#[tokio::test]
async fn empty_multi_handler_reports_method_not_found() {
    let handler = MultiHandler::new(Vec::new());
    let err = handler.handle("missing", Value::Null).await.unwrap_err();
    assert!(err.is_method_not_found());
}

struct BidiFirst;

#[async_trait::async_trait]
impl Handler for BidiFirst {
    async fn handle(&self, method: &str, _params: Value) -> Result<Value, Error> {
        Ok(Value::String(format!("unary-{method}")))
    }

    fn accepts_bidi(&self, method: &str) -> bool {
        method == "bidi"
    }

    async fn handle_bidi(
        &self,
        _method: &str,
        _params: Value,
        stream: crate::stream::ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        stream.cancel().await
    }
}

#[tokio::test]
async fn dispatch_skips_methods_owned_by_bidi_handlers() {
    let handler = MultiHandler::new(vec![Arc::new(BidiFirst)]);
    // A method claimed by the bidi stream path must not be answered by the
    // unary dispatch, even when the service could handle it unary.
    let err = handler.handle("bidi", Value::Null).await.unwrap_err();
    assert!(err.is_method_not_found());
    // Other methods still dispatch normally.
    let value = handler.handle("other", Value::Null).await.unwrap();
    assert_eq!(value, Value::String("unary-other".to_string()));
}

struct OwnedDownstreamMissing;

#[async_trait::async_trait]
impl Handler for OwnedDownstreamMissing {
    fn accepts_method(&self, method: &str) -> Option<bool> {
        Some(method == "proxy")
    }

    async fn handle(&self, _method: &str, _params: Value) -> Result<Value, Error> {
        Err(Error::method_not_found("downstream.missing"))
    }
}

struct FallbackProxy;

#[async_trait::async_trait]
impl Handler for FallbackProxy {
    fn accepts_method(&self, method: &str) -> Option<bool> {
        Some(method == "proxy")
    }

    async fn handle(&self, _method: &str, _params: Value) -> Result<Value, Error> {
        Ok(Value::String("wrong-service".to_string()))
    }
}

#[tokio::test]
async fn multi_handler_accepts_method_preserves_downstream_method_not_found() {
    let multi = MultiHandler::new(vec![
        Arc::new(OwnedDownstreamMissing),
        Arc::new(FallbackProxy),
    ]);
    assert_eq!(multi.accepts_method("proxy"), Some(true));
    assert_eq!(multi.accepts_method("other"), Some(false));
    let err = multi.handle("proxy", Value::Null).await.unwrap_err();
    assert!(matches!(
        err,
        Error::Rpc {
            code: crate::ErrorCode::MethodNotFound,
            message,
            ..
        } if message == "method not found: downstream.missing"
    ));
}
