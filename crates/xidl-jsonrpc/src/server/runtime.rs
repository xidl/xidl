use super::builder::ServerBuilder;
use super::handler::MultiHandler;
use super::session::{
    ServerSession, SessionConfig, SessionErrorCallback, SessionLimits, SessionTimeouts,
};
use crate::Error;
use crate::codec::Codec;
use crate::transport::{AcceptError, Listener, PeerInfo};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Semaphore, watch};
use tokio::task::{JoinError, JoinSet};

pub(super) type AcceptFilter = Arc<dyn Fn(&PeerInfo) -> bool + Send + Sync>;

pub(super) struct ServerConfig {
    pub(super) codec: Codec,
    pub(super) max_in_flight: usize,
    pub(super) max_in_flight_per_connection: usize,
    pub(super) max_connections: usize,
    pub(super) max_batch_size: usize,
    pub(super) shutdown_grace_period: Duration,
    pub(super) timeouts: SessionTimeouts,
    pub(super) accept_filter: Option<AcceptFilter>,
    pub(super) on_session_error: Option<SessionErrorCallback>,
}

/// JSON-RPC server bound to a transport listener.
pub struct Server {
    listener: Box<dyn Listener>,
    endpoint: Option<String>,
    services: Vec<Arc<dyn crate::Handler>>,
    config: ServerConfig,
}

impl Server {
    /// Creates a new server builder.
    pub fn builder() -> ServerBuilder {
        ServerBuilder::new()
    }

    pub(super) fn from_parts(
        listener: Box<dyn Listener>,
        endpoint: Option<String>,
        services: Vec<Arc<dyn crate::Handler>>,
        config: ServerConfig,
    ) -> Self {
        Self {
            listener,
            endpoint,
            services,
            config,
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
    /// draining active connection sessions up to the configured grace period.
    pub async fn serve_with_shutdown<F>(self, shutdown: F) -> Result<(), Error>
    where
        F: Future<Output = ()>,
    {
        let handler = Arc::new(MultiHandler::new(self.services));
        let limits = SessionLimits::new(
            Arc::new(Semaphore::new(self.config.max_in_flight)),
            self.config.max_in_flight_per_connection,
        )
        .with_max_batch_size(self.config.max_batch_size);
        let on_session_error = self.config.on_session_error;
        let accept_filter = self.config.accept_filter;
        let max_connections = self.config.max_connections;
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut sessions = JoinSet::new();
        let mut shutdown_triggered = false;
        tokio::pin!(shutdown);

        let exit_result = loop {
            tokio::select! {
                _ = &mut shutdown => {
                    shutdown_triggered = true;
                    let _ = shutdown_tx.send(true);
                    break Ok(());
                }
                accepted = self.listener.accept(), if sessions.len() < max_connections => {
                    let (stream, peer) = match accepted {
                        Ok(v) => v,
                        Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => break Ok(()),
                        Err(err) if AcceptError::is_transient(&err) => continue,
                        Err(err) if AcceptError::is_resource_exhausted(&err) => {
                            tokio::select! {
                                _ = &mut shutdown => {
                                    shutdown_triggered = true;
                                    let _ = shutdown_tx.send(true);
                                    break Ok(());
                                }
                                _ = tokio::time::sleep(AcceptError::RESOURCE_EXHAUSTED_BACKOFF) => {
                                    continue;
                                }
                            }
                        }
                        Err(err) => break Err(err.into()),
                    };
                    if let Some(filter) = accept_filter.as_ref()
                        && !filter(&peer)
                    {
                        drop(stream);
                        continue;
                    }
                    let handler = handler.clone();
                    let session_config = SessionConfig::new(self.config.codec, limits.clone())
                        .with_timeouts(self.config.timeouts)
                        .with_shutdown(shutdown_rx.clone())
                        .with_error_callback(on_session_error.clone());
                    let on_session_error = on_session_error.clone();
                    sessions.spawn(async move {
                        let mut session = ServerSession::new(stream, handler, session_config);
                        if let Err(error) = session.run().await
                            && let Some(callback) = on_session_error.as_ref()
                        {
                            callback(error);
                        }
                    });
                }
                Some(outcome) = sessions.join_next(), if !sessions.is_empty() => {
                    Self::report_join_outcome(outcome, on_session_error.as_ref());
                }
            }
        };

        if !shutdown_triggered {
            while !sessions.is_empty() {
                tokio::select! {
                    _ = &mut shutdown => {
                        shutdown_triggered = true;
                        let _ = shutdown_tx.send(true);
                        break;
                    }
                    Some(outcome) = sessions.join_next() => {
                        Self::report_join_outcome(outcome, on_session_error.as_ref());
                    }
                }
            }
        }
        if shutdown_triggered {
            Self::drain_with_grace_period(
                &mut sessions,
                self.config.shutdown_grace_period,
                on_session_error.as_ref(),
            )
            .await;
        }
        exit_result
    }

    async fn drain_all(
        sessions: &mut JoinSet<()>,
        on_session_error: Option<&SessionErrorCallback>,
    ) {
        while let Some(outcome) = sessions.join_next().await {
            Self::report_join_outcome(outcome, on_session_error);
        }
    }

    async fn drain_with_grace_period(
        sessions: &mut JoinSet<()>,
        grace_period: Duration,
        on_session_error: Option<&SessionErrorCallback>,
    ) {
        if tokio::time::timeout(grace_period, Self::drain_all(sessions, on_session_error))
            .await
            .is_err()
        {
            sessions.abort_all();
            while let Some(outcome) = sessions.join_next().await {
                if let Err(err) = outcome
                    && !err.is_cancelled()
                    && let Some(callback) = on_session_error
                {
                    callback(Error::Protocol("server session task panicked"));
                }
            }
        }
    }

    fn report_join_outcome(
        outcome: Result<(), JoinError>,
        on_session_error: Option<&SessionErrorCallback>,
    ) {
        if outcome.is_err()
            && let Some(callback) = on_session_error
        {
            callback(Error::Protocol("server session task panicked"));
        }
    }
}
