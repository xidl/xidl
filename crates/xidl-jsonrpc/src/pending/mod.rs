mod dispatcher;

use crate::{Error, RpcResponse};
use dashmap::DashMap;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::oneshot;

pub(crate) use dispatcher::{DispatcherConfig, RequestDispatcher, RpcReader, RpcWriter};

/// Response senders registered by request id while a call is in flight.
pub(crate) struct Pending {
    entries: DashMap<u64, oneshot::Sender<Result<Value, Error>>>,
}

impl Pending {
    /// Creates an empty pending-request table.
    pub(crate) fn new() -> Self {
        Self {
            entries: DashMap::new(),
        }
    }

    /// Registers the response sender for `request_id`.
    pub(crate) fn insert(&self, request_id: u64, sender: oneshot::Sender<Result<Value, Error>>) {
        self.entries.insert(request_id, sender);
    }

    /// Removes and returns the sender registered for `request_id`.
    pub(crate) fn remove(&self, request_id: u64) -> Option<oneshot::Sender<Result<Value, Error>>> {
        self.entries.remove(&request_id).map(|(_, sender)| sender)
    }

    /// Fails every pending request with a protocol error.
    pub(crate) fn fail_all(&self, message: &'static str) {
        let request_ids = self
            .entries
            .iter()
            .map(|entry| *entry.key())
            .collect::<Vec<_>>();
        for request_id in request_ids {
            if let Some(sender) = self.remove(request_id) {
                let _ = sender.send(Err(Error::Protocol(message)));
            }
        }
    }

    /// Routes one response or batch to its pending request, passing id-less
    /// messages to `notify`.
    pub(crate) fn route(&self, value: Value, notify: &mut dyn FnMut(Value)) {
        if let Value::Array(items) = value {
            for item in items {
                self.route(item, notify);
            }
            return;
        }
        let Some(id) = value.get("id") else {
            notify(value);
            return;
        };
        let Some(request_id) = id.as_u64() else {
            return;
        };
        let Some(sender) = self.remove(request_id) else {
            return;
        };
        let result = serde_json::from_value::<RpcResponse>(value)
            .map_err(Error::from)
            .and_then(RpcResponse::into_result);
        let _ = sender.send(result);
    }
}

/// Removes a request id from the pending table when its call future is dropped.
pub(crate) struct PendingRequest {
    request_id: u64,
    pending: Arc<Pending>,
}

impl PendingRequest {
    /// Creates a guard that unregisters `request_id` on drop.
    pub(crate) fn new(request_id: u64, pending: Arc<Pending>) -> Self {
        Self {
            request_id,
            pending,
        }
    }
}

impl Drop for PendingRequest {
    fn drop(&mut self) {
        self.pending.remove(self.request_id);
    }
}
