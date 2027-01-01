use crate::Error;
use crate::codec::Codec;
use crate::server::handler::MultiHandler;
use crate::server::session::{
    DEFAULT_MAX_BATCH_SIZE, DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION, ServerSession, SessionLimits,
};
use crate::transport::{AcceptError, IoListener, Listener, Stream, TransportOptions};
use std::future::Future;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

struct ServerBinding {
    listener: Box<dyn Listener>,
    endpoint: Option<String>,
}

type SessionErrorCallback = Arc<dyn Fn(Error) + Send + Sync>;

const DEFAULT_MAX_IN_FLIGHT: usize = 256;
const DEFAULT_MAX_CONNECTIONS: usize = 1024;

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
    on_session_error: Option<SessionErrorCallback>,
}

/// JSON-RPC server bound to a transport listener.
pub struct Server {
    listener: Box<dyn Listener>,
    endpoint: Option<String>,
    services: Vec<Arc<dyn crate::Handler>>,
    codec: Codec,
    max_in_flight: usize,
    max_in_flight_per_connection: usize,
    max_connections: usize,
    max_batch_size: usize,
    on_session_error: Option<SessionErrorCallback>,
}

impl Server {
    /// Creates a new server builder.
    pub fn builder() -> ServerBuilder {
        ServerBuilder {
            listener: None,
            endpoint: None,
            services: Vec::new(),
            codec: Codec::json(),
            max_in_flight: DEFAULT_MAX_IN_FLIGHT,
            max_in_flight_per_connection: DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_batch_size: DEFAULT_MAX_BATCH_SIZE,
            on_session_error: None,
        }
    }

    /// Returns the bound endpoint, when available.
    pub fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }

    /// Serves incoming connections until the listener stops accepting streams.
    pub async fn serve(self) -> Result<(), Error> {
        self.serve_with_shutdown(std::future::pending::<()>()).await
    }

    /// Serves incoming connections until `shutdown` resolves or the listener stops,
    /// draining active connection sessions before returning.
    pub async fn serve_with_shutdown<F>(self, shutdown: F) -> Result<(), Error>
    where
        F: Future<Output = ()>,
    {
        let handler = Arc::new(MultiHandler::new(self.services));
        let limits = SessionLimits::new(
            Arc::new(Semaphore::new(self.max_in_flight)),
            self.max_in_flight_per_connection,
        )
        .with_max_batch_size(self.max_batch_size);
        let on_session_error = self.on_session_error;
        let max_connections = self.max_connections;
        let mut sessions = JoinSet::new();
        tokio::pin!(shutdown);
        let exit_result = loop {
            tokio::select! {
                _ = &mut shutdown => break Ok(()),
                accepted = self.listener.accept(), if sessions.len() < max_connections => {
                    let (stream, _peer) = match accepted {
                        Ok(v) => v,
                        Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => break Ok(()),
                        Err(err) if AcceptError::is_transient(&err) => continue,
                        Err(err) => break Err(err.into()),
                    };
                    let handler = handler.clone();
                    let limits = limits.clone();
                    let on_session_error = on_session_error.clone();
                    sessions.spawn(async move {
                        let mut session = ServerSession::with_limits(
                            stream,
                            handler,
                            self.codec,
                            limits,
                        );
                        if let Err(error) = session.run().await {
                            if let Some(callback) = on_session_error.as_ref() {
                                callback(error);
                            }
                        }
                    });
                }
                Some(outcome) = sessions.join_next(), if !sessions.is_empty() => {
                    if outcome.is_err()
                        && let Some(callback) = on_session_error.as_ref()
                    {
                        callback(Error::Protocol("server session task panicked"));
                    }
                }
            }
        };
        while let Some(outcome) = sessions.join_next().await {
            if outcome.is_err()
                && let Some(callback) = on_session_error.as_ref()
            {
                callback(Error::Protocol("server session task panicked"));
            }
        }
        exit_result
    }
}

impl ServerBuilder {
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

    async fn resolve_binding(self) -> Result<(ServerBinding, Vec<Arc<dyn crate::Handler>>), Error> {
        if self.listener.is_some() && self.endpoint.is_some() {
            return Err(Error::Protocol("listener already set"));
        }

        let binding = if let Some(listener) = self.listener {
            ServerBinding {
                endpoint: listener.endpoint(),
                listener,
            }
        } else if let Some(endpoint) = self.endpoint {
            let options = TransportOptions::new()
                .with_frame_kind(self.codec.frame_kind())
                .with_max_frame_len(self.codec.max_frame_len());
            let (listener, endpoint) = options.bind(&endpoint).await?.into_parts();
            ServerBinding {
                listener,
                endpoint: Some(endpoint),
            }
        } else {
            return Err(Error::Protocol("missing listener"));
        };

        Ok((binding, self.services))
    }

    /// Builds a server from the configured listener or endpoint.
    pub async fn build(self) -> Result<Server, Error> {
        let codec = self.codec;
        let max_in_flight = self.max_in_flight;
        let max_in_flight_per_connection = self.max_in_flight_per_connection;
        let max_connections = self.max_connections;
        let max_batch_size = self.max_batch_size;
        let on_session_error = self.on_session_error.clone();
        let (binding, services) = self.resolve_binding().await?;

        Ok(Server {
            listener: binding.listener,
            endpoint: binding.endpoint,
            services,
            codec,
            max_in_flight,
            max_in_flight_per_connection,
            max_connections,
            max_batch_size,
            on_session_error,
        })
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
