use super::runtime::{AcceptFilter, Server, ServerConfig};
use super::session::{
    DEFAULT_MAX_BATCH_SIZE, DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION, SessionErrorCallback,
    SessionTimeouts,
};
use crate::Error;
use crate::codec::Codec;
use crate::transport::{IoListener, Listener, PeerInfo, Stream, TransportOptions};
use std::sync::Arc;
use std::time::Duration;

const DEFAULT_MAX_IN_FLIGHT: usize = 256;
const DEFAULT_MAX_CONNECTIONS: usize = 1024;
const DEFAULT_SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_secs(5);

struct ServerBinding {
    listener: Box<dyn Listener>,
    endpoint: Option<String>,
}

/// Builder for composing one or more JSON-RPC handlers into a server.
pub struct ServerBuilder {
    listener: Option<Box<dyn Listener>>,
    endpoint: Option<String>,
    services: Vec<Arc<dyn crate::Handler>>,
    codec: Codec,
    max_in_flight: usize,
    max_in_flight_per_connection: usize,
    max_connections: usize,
    max_batch_size: usize,
    shutdown_grace_period: Duration,
    timeouts: SessionTimeouts,
    accept_filter: Option<AcceptFilter>,
    on_session_error: Option<SessionErrorCallback>,
}

impl ServerBuilder {
    pub(super) fn new() -> Self {
        Self {
            listener: None,
            endpoint: None,
            services: Vec::new(),
            codec: Codec::json(),
            max_in_flight: DEFAULT_MAX_IN_FLIGHT,
            max_in_flight_per_connection: DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_batch_size: DEFAULT_MAX_BATCH_SIZE,
            shutdown_grace_period: DEFAULT_SHUTDOWN_GRACE_PERIOD,
            timeouts: SessionTimeouts::default(),
            accept_filter: None,
            on_session_error: None,
        }
    }

    /// Uses an existing listener for the server.
    pub fn with_listener<L>(mut self, listener: L) -> Self
    where
        L: Listener + 'static,
    {
        self.listener = Some(Box::new(listener));
        self
    }

    /// Binds the server to an endpoint string handled by `xidl_jsonrpc`.
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = Some(endpoint.into());
        self
    }

    /// Adds a handler service to the server.
    pub fn with_service<S>(mut self, service: S) -> Self
    where
        S: crate::Handler + 'static,
    {
        self.services.push(Arc::new(service));
        self
    }

    /// Sets the maximum number of in-flight requests across all connections.
    pub fn with_max_in_flight(mut self, max_in_flight: usize) -> Self {
        self.max_in_flight = max_in_flight.max(1);
        self
    }

    /// Sets the maximum number of in-flight requests per accepted connection.
    pub fn with_max_in_flight_per_connection(mut self, max_in_flight: usize) -> Self {
        self.max_in_flight_per_connection = max_in_flight.max(1);
        self
    }

    /// Sets the maximum number of concurrent connection sessions accepted by the server.
    pub fn with_max_connections(mut self, max_connections: usize) -> Self {
        self.max_connections = max_connections.max(1);
        self
    }

    /// Sets the maximum number of requests allowed in a single JSON-RPC batch.
    pub fn with_max_batch_size(mut self, max_batch_size: usize) -> Self {
        self.max_batch_size = max_batch_size.max(1);
        self
    }

    /// Sets the maximum wire-frame payload size, in bytes, accepted and emitted by the server.
    pub fn with_max_frame_len(mut self, max_frame_len: usize) -> Self {
        self.codec = self.codec.with_max_frame_len(max_frame_len);
        self
    }

    /// Sets how long [`Server::serve_with_shutdown`] waits for active sessions before aborting.
    pub fn with_shutdown_grace_period(mut self, grace_period: Duration) -> Self {
        self.shutdown_grace_period = grace_period;
        self
    }

    /// Sets the timeout for finishing a frame read once its first byte has arrived.
    pub fn with_read_timeout(mut self, timeout: Duration) -> Self {
        self.timeouts.read_timeout = Some(timeout);
        self
    }

    /// Sets the timeout for flushing a response or stream frame to a peer.
    pub fn with_write_timeout(mut self, timeout: Duration) -> Self {
        self.timeouts.write_timeout = Some(timeout);
        self
    }

    /// Sets an optional idle timeout for connections with no in-flight requests.
    pub fn with_idle_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.timeouts.idle_timeout = timeout;
        self
    }

    /// Registers a filter deciding whether an accepted peer may establish a session.
    pub fn with_accept_filter<F>(mut self, filter: F) -> Self
    where
        F: Fn(&PeerInfo) -> bool + Send + Sync + 'static,
    {
        self.accept_filter = Some(Arc::new(filter));
        self
    }

    /// Registers a callback invoked when a connection session terminates with an error.
    pub fn with_session_error_handler<F>(mut self, on_error: F) -> Self
    where
        F: Fn(Error) + Send + Sync + 'static,
    {
        self.on_session_error = Some(Arc::new(on_error));
        self
    }

    /// Serves requests over an existing stream by wrapping it in a listener.
    pub fn with_stream<S>(self, stream: S) -> Self
    where
        S: Stream + Unpin + Send + 'static,
    {
        self.with_listener(IoListener::from_stream(stream))
    }

    /// Serves requests using length-prefixed MessagePack framing.
    #[cfg(feature = "msgpack")]
    pub fn with_msgpack(mut self) -> Self {
        self.codec = self.codec.with_msgpack();
        self
    }

    async fn resolve_binding(
        listener: Option<Box<dyn Listener>>,
        endpoint: Option<String>,
        codec: Codec,
    ) -> Result<ServerBinding, Error> {
        if listener.is_some() && endpoint.is_some() {
            return Err(Error::Protocol("listener already set"));
        }

        if let Some(listener) = listener {
            Ok(ServerBinding {
                endpoint: listener.endpoint(),
                listener,
            })
        } else if let Some(endpoint) = endpoint {
            let options = TransportOptions::new()
                .with_frame_kind(codec.frame_kind())
                .with_max_frame_len(codec.max_frame_len());
            let (listener, endpoint) = options.bind(&endpoint).await?.into_parts();
            Ok(ServerBinding {
                listener,
                endpoint: Some(endpoint),
            })
        } else {
            Err(Error::Protocol("missing listener"))
        }
    }

    /// Builds a server from the configured listener or endpoint.
    pub async fn build(self) -> Result<Server, Error> {
        let binding = Self::resolve_binding(self.listener, self.endpoint, self.codec).await?;
        let config = ServerConfig {
            codec: self.codec,
            max_in_flight: self.max_in_flight,
            max_in_flight_per_connection: self.max_in_flight_per_connection,
            max_connections: self.max_connections,
            max_batch_size: self.max_batch_size,
            shutdown_grace_period: self.shutdown_grace_period,
            timeouts: self.timeouts,
            accept_filter: self.accept_filter,
            on_session_error: self.on_session_error,
        };
        Ok(Server::from_parts(
            binding.listener,
            binding.endpoint,
            self.services,
            config,
        ))
    }

    /// Binds and builds a server on the given endpoint.
    pub async fn build_on<S>(self, endpoint: S) -> Result<Server, Error>
    where
        S: AsRef<str>,
    {
        self.with_endpoint(endpoint.as_ref()).build().await
    }

    /// Builds and immediately serves the configured server.
    pub async fn serve(self) -> Result<(), Error> {
        self.build().await?.serve().await
    }

    /// Binds, builds, and immediately serves the server on the endpoint.
    pub async fn serve_on<S>(self, endpoint: S) -> Result<(), Error>
    where
        S: AsRef<str>,
    {
        self.build_on(endpoint).await?.serve().await
    }
}
