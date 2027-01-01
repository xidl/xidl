use crate::Error;
use crate::codec::Codec;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Semaphore, watch};

pub(crate) const DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION: usize = 64;
pub(crate) const DEFAULT_MAX_BATCH_SIZE: usize = 128;
pub(crate) const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const DEFAULT_WRITE_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) type SessionErrorCallback = Arc<dyn Fn(Error) + Send + Sync>;

/// Concurrency and batching limits applied to a [`ServerSession`](super::ServerSession).
#[derive(Clone)]
pub(crate) struct SessionLimits {
    pub(super) global_in_flight: Arc<Semaphore>,
    pub(super) max_in_flight_per_connection: usize,
    pub(super) max_batch_size: usize,
}

impl SessionLimits {
    pub(crate) fn new(
        global_in_flight: Arc<Semaphore>,
        max_in_flight_per_connection: usize,
    ) -> Self {
        Self {
            global_in_flight,
            max_in_flight_per_connection: max_in_flight_per_connection.max(1),
            max_batch_size: DEFAULT_MAX_BATCH_SIZE,
        }
    }

    pub(crate) fn with_max_batch_size(mut self, max_batch_size: usize) -> Self {
        self.max_batch_size = max_batch_size.max(1);
        self
    }
}

/// Read, write, and idle timeout configuration applied to a [`ServerSession`](super::ServerSession).
#[derive(Clone, Copy, Debug)]
pub(crate) struct SessionTimeouts {
    pub(crate) read_timeout: Option<Duration>,
    pub(crate) write_timeout: Option<Duration>,
    pub(crate) idle_timeout: Option<Duration>,
}

impl Default for SessionTimeouts {
    fn default() -> Self {
        Self {
            read_timeout: Some(DEFAULT_READ_TIMEOUT),
            write_timeout: Some(DEFAULT_WRITE_TIMEOUT),
            idle_timeout: None,
        }
    }
}

/// Complete configuration passed when constructing a [`ServerSession`](super::ServerSession).
#[derive(Clone)]
pub(crate) struct SessionConfig {
    pub(super) codec: Codec,
    pub(super) limits: SessionLimits,
    pub(super) timeouts: SessionTimeouts,
    pub(super) shutdown: Option<watch::Receiver<bool>>,
    pub(super) on_session_error: Option<SessionErrorCallback>,
}

impl SessionConfig {
    pub(crate) fn new(codec: Codec, limits: SessionLimits) -> Self {
        Self {
            codec,
            limits,
            timeouts: SessionTimeouts::default(),
            shutdown: None,
            on_session_error: None,
        }
    }

    pub(crate) fn with_timeouts(mut self, timeouts: SessionTimeouts) -> Self {
        self.timeouts = timeouts;
        self
    }

    pub(crate) fn with_shutdown(mut self, shutdown: watch::Receiver<bool>) -> Self {
        self.shutdown = Some(shutdown);
        self
    }

    pub(crate) fn with_error_callback(mut self, on_error: Option<SessionErrorCallback>) -> Self {
        self.on_session_error = on_error;
        self
    }
}
