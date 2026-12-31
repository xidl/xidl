use crate::Error;
use serde_json::Value;
use std::sync::Arc;

/// Trait implemented by JSON-RPC handler services.
#[async_trait::async_trait]
pub trait Handler: Send + Sync {
    /// Handles a unary JSON-RPC request.
    async fn handle(&self, method: &str, params: Value) -> Result<Value, Error>;

    /// Optionally reports whether this handler owns unary `method`.
    ///
    /// Returning `Some(true)` prevents [`Server`](crate::Server) from falling
    /// through to other services if `handle` returns a downstream
    /// `MethodNotFound` error. Returning `None` keeps legacy fallback dispatch.
    fn accepts_method(&self, _method: &str) -> Option<bool> {
        None
    }

    /// Validates a streaming request before the server acknowledges it.
    async fn validate_bidi(&self, _method: &str, _params: &Value) -> Result<(), Error> {
        Ok(())
    }

    /// Returns whether the handler accepts bidirectional streaming for `method`.
    fn accepts_bidi(&self, _method: &str) -> bool {
        false
    }

    /// Handles a bidirectional JSON-RPC stream for `method`.
    async fn handle_bidi(
        &self,
        method: &str,
        _params: Value,
        _stream: crate::stream::ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        Err(Error::method_not_found(method))
    }
}

#[async_trait::async_trait]
impl<T> Handler for Arc<T>
where
    T: Handler,
{
    async fn handle(&self, method: &str, params: Value) -> Result<Value, Error> {
        (**self).handle(method, params).await
    }

    fn accepts_method(&self, method: &str) -> Option<bool> {
        (**self).accepts_method(method)
    }

    async fn validate_bidi(&self, method: &str, params: &Value) -> Result<(), Error> {
        (**self).validate_bidi(method, params).await
    }

    fn accepts_bidi(&self, method: &str) -> bool {
        (**self).accepts_bidi(method)
    }

    async fn handle_bidi(
        &self,
        method: &str,
        params: Value,
        stream: crate::stream::ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        (**self).handle_bidi(method, params, stream).await
    }
}

pub(crate) struct MultiHandler {
    services: Vec<Arc<dyn Handler>>,
}

impl MultiHandler {
    pub(crate) fn new(services: Vec<Arc<dyn Handler>>) -> Self {
        Self { services }
    }

    async fn dispatch(&self, method: &str, params: Value) -> Result<Value, Error> {
        for service in &self.services {
            if service.accepts_bidi(method) {
                continue;
            }
            match service.accepts_method(method) {
                Some(false) => continue,
                Some(true) => return service.handle(method, params).await,
                None => match service.handle(method, params.clone()).await {
                    Ok(value) => return Ok(value),
                    Err(err) if err.is_method_not_found() => continue,
                    Err(err) => return Err(err),
                },
            }
        }
        Err(Error::method_not_found(method))
    }

    fn bidi_service(&self, method: &str) -> Option<&dyn Handler> {
        self.services
            .iter()
            .find(|service| service.accepts_bidi(method))
            .map(|service| service.as_ref())
    }
}

#[async_trait::async_trait]
impl Handler for MultiHandler {
    async fn handle(&self, method: &str, params: Value) -> Result<Value, Error> {
        self.dispatch(method, params).await
    }

    fn accepts_method(&self, method: &str) -> Option<bool> {
        let mut saw_unknown = false;
        for service in &self.services {
            match service.accepts_method(method) {
                Some(true) => return Some(true),
                Some(false) => {}
                None => saw_unknown = true,
            }
        }
        if saw_unknown { None } else { Some(false) }
    }

    async fn validate_bidi(&self, method: &str, params: &Value) -> Result<(), Error> {
        if let Some(service) = self.bidi_service(method) {
            return service.validate_bidi(method, params).await;
        }
        Err(Error::method_not_found(method))
    }

    fn accepts_bidi(&self, method: &str) -> bool {
        self.bidi_service(method).is_some()
    }

    async fn handle_bidi(
        &self,
        method: &str,
        params: Value,
        stream: crate::stream::ReaderWriter<Value, Value>,
    ) -> Result<(), Error> {
        if let Some(service) = self.bidi_service(method) {
            return service.handle_bidi(method, params, stream).await;
        }
        Err(Error::method_not_found(method))
    }
}

#[cfg(test)]
mod test;
