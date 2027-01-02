mod buffered_stream;
mod config;
mod dispatch;
mod request;
mod response;
#[cfg(test)]
mod tests;

pub(crate) use config::{
    DEFAULT_MAX_BATCH_SIZE, DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION, SessionConfig,
    SessionErrorCallback, SessionLimits, SessionTimeouts,
};

use crate::codec::{Codec, FrameReadError};
use crate::{Error, Handler, RpcResponse};
use buffered_stream::BufferedStream;
use dispatch::{BidiRunContext, SessionDispatch};
use request::{ParsedRequest, RequestParser};
use response::{ResponseCodec, ResponseWriter};
use serde_json::Value;
use std::sync::Arc;
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader, BufWriter, ReadHalf, WriteHalf,
};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinSet;

pub(crate) struct ServerSession<RW, H> {
    reader: Option<BufReader<ReadHalf<RW>>>,
    writer: Option<Arc<Mutex<BufWriter<WriteHalf<RW>>>>>,
    handler: Arc<H>,
    codec: Codec,
    local_in_flight: Arc<Semaphore>,
    global_in_flight: Arc<Semaphore>,
    max_batch_size: usize,
    timeouts: SessionTimeouts,
    shutdown: Option<watch::Receiver<bool>>,
    on_session_error: Option<SessionErrorCallback>,
    tasks: JoinSet<Result<(), Error>>,
}

impl<RW, H> ServerSession<RW, H>
where
    H: Handler + 'static,
    RW: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    pub(crate) fn new(stream: RW, handler: H, config: SessionConfig) -> Self {
        let (read_half, write_half) = tokio::io::split(stream);
        Self {
            reader: Some(BufReader::new(read_half)),
            writer: Some(Arc::new(Mutex::new(BufWriter::new(write_half)))),
            handler: Arc::new(handler),
            codec: config.codec,
            local_in_flight: Arc::new(Semaphore::new(config.limits.max_in_flight_per_connection)),
            global_in_flight: config.limits.global_in_flight,
            max_batch_size: config.limits.max_batch_size,
            timeouts: config.timeouts,
            shutdown: config.shutdown,
            on_session_error: config.on_session_error,
            tasks: JoinSet::new(),
        }
    }

    pub(crate) async fn run(&mut self) -> Result<(), Error> {
        loop {
            if !self.wait_for_next_frame().await? {
                break;
            }
            let Some(value) = self.read_next_frame().await? else {
                break;
            };
            let continue_loop = match value {
                Value::Array(items) => self.spawn_batch(items).await?,
                other => self.handle_value(other).await?,
            };
            if !continue_loop {
                break;
            }
        }
        self.await_tasks().await
    }

    /// Waits for bytes on `reader` while reaping finished tasks, honoring shutdown and idle timeouts.
    async fn wait_for_next_frame(&mut self) -> Result<bool, Error> {
        self.reap_finished()?;
        if self.is_shutting_down() {
            return Ok(false);
        }
        let Some(reader) = self.reader.as_mut() else {
            return Ok(false);
        };
        let mut idle_sleep = self
            .timeouts
            .idle_timeout
            .filter(|_| self.tasks.is_empty())
            .map(|dur| Box::pin(tokio::time::sleep(dur)));
        loop {
            tokio::select! {
                biased;
                _ = Self::wait_shutdown(&mut self.shutdown) => {
                    return Ok(false);
                }
                buffered = reader.fill_buf() => {
                    return Ok(!buffered?.is_empty());
                }
                Some(result) = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    result.map_err(|_| Error::Protocol("server request task failed"))??;
                    if self.tasks.is_empty() {
                        idle_sleep = self
                            .timeouts
                            .idle_timeout
                            .map(|dur| Box::pin(tokio::time::sleep(dur)));
                    }
                }
                _ = async {
                    if let Some(sleep) = idle_sleep.as_mut() {
                        sleep.await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                }, if idle_sleep.is_some() => {
                    return Err(Error::Io(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "server session idle timeout elapsed",
                    )));
                }
            }
        }
    }

    async fn read_next_frame(&mut self) -> Result<Option<Value>, Error> {
        loop {
            let Some(reader) = self.reader.as_mut() else {
                return Ok(None);
            };
            let read_result = match self.timeouts.read_timeout {
                Some(timeout) => {
                    tokio::select! {
                        biased;
                        _ = Self::wait_shutdown(&mut self.shutdown) => return Ok(None),
                        timed = tokio::time::timeout(timeout, self.codec.read_framed::<_, Value>(reader)) => {
                            match timed {
                                Ok(res) => res,
                                Err(_) => {
                                    return Err(Error::Io(std::io::Error::new(
                                        std::io::ErrorKind::TimedOut,
                                        "server session frame read timeout elapsed",
                                    )));
                                }
                            }
                        }
                    }
                }
                None => {
                    tokio::select! {
                        biased;
                        _ = Self::wait_shutdown(&mut self.shutdown) => return Ok(None),
                        res = self.codec.read_framed::<_, Value>(reader) => res,
                    }
                }
            };
            match read_result {
                Ok(value) => return Ok(value),
                Err(FrameReadError::Recoverable(err)) => {
                    self.write_wire_error(None, err).await?;
                    if !self.wait_for_next_frame().await? {
                        return Ok(None);
                    }
                }
                Err(FrameReadError::Fatal(err)) if matches!(err, Error::FrameTooLarge { .. }) => {
                    self.write_wire_error(None, err).await?;
                    return Ok(None);
                }
                Err(FrameReadError::Fatal(err)) => return Err(err),
            }
        }
    }

    fn is_shutting_down(&self) -> bool {
        self.shutdown.as_ref().is_some_and(|rx| *rx.borrow())
    }

    async fn wait_shutdown(shutdown: &mut Option<watch::Receiver<bool>>) {
        let Some(rx) = shutdown.as_mut() else {
            std::future::pending::<()>().await;
            return;
        };
        if *rx.borrow() {
            return;
        }
        while rx.changed().await.is_ok() {
            if *rx.borrow() {
                return;
            }
        }
    }

    async fn handle_value(&mut self, value: Value) -> Result<bool, Error> {
        match RequestParser::parse(value) {
            Ok(request) => self.handle_request(request).await,
            Err(invalid) => {
                self.write_wire_error(invalid.id, Error::Protocol(invalid.reason))
                    .await?;
                Ok(true)
            }
        }
    }

    async fn spawn_batch(&mut self, items: Vec<Value>) -> Result<bool, Error> {
        if items.is_empty() {
            self.write_wire_error(None, Error::Protocol("empty batch"))
                .await?;
            return Ok(true);
        }
        if items.len() > self.max_batch_size {
            self.write_wire_error(None, Error::Protocol("batch exceeds maximum size"))
                .await?;
            return Ok(true);
        }
        let Some((global, local)) = self.acquire_permits_or_shutdown().await? else {
            return Ok(false);
        };
        let Some(writer) = self.writer.as_ref().cloned() else {
            return Err(Error::Protocol("missing stream"));
        };
        let handler = self.handler.clone();
        let codec = self.codec;
        let write_timeout = self.timeouts.write_timeout;
        let on_error = self.on_session_error.clone();
        self.tasks.spawn(async move {
            let _permits = (global, local);
            let responses = SessionDispatch::process_batch(handler, items, on_error.as_ref()).await;
            if responses.is_empty() {
                return Ok(());
            }
            ResponseWriter::write_batch(&writer, codec, write_timeout, responses).await
        });
        Ok(true)
    }

    #[cfg(test)]
    async fn process_batch(
        handler: Arc<H>,
        items: Vec<Value>,
        on_error: Option<&SessionErrorCallback>,
    ) -> Vec<RpcResponse> {
        SessionDispatch::process_batch(handler, items, on_error).await
    }

    async fn handle_request(&mut self, request: ParsedRequest) -> Result<bool, Error> {
        if self.handler.accepts_bidi(&request.method) {
            return self.handle_bidi_request(request).await;
        }
        let Some((global, local)) = self.acquire_permits_or_shutdown().await? else {
            return Ok(false);
        };
        let Some(writer) = self.writer.as_ref().cloned() else {
            return Err(Error::Protocol("missing stream"));
        };
        let handler = self.handler.clone();
        let codec = self.codec;
        let write_timeout = self.timeouts.write_timeout;
        let on_error = self.on_session_error.clone();
        self.tasks.spawn(async move {
            let _permits = (global, local);
            let response =
                SessionDispatch::invoke_unary(&*handler, request, on_error.as_ref()).await;
            if response.id.is_some() {
                ResponseWriter::write_response(&writer, codec, write_timeout, response).await?;
            }
            Ok(())
        });
        Ok(true)
    }

    async fn handle_bidi_request(&mut self, request: ParsedRequest) -> Result<bool, Error> {
        let Some(request_id) = request.id.as_ref() else {
            // Notifications cannot perform a streaming handshake; reject without
            // calling `take_stream()` and stay silent per JSON-RPC 2.0.
            return Ok(true);
        };
        if request_id.is_null() {
            self.write_wire_error(
                Some(Value::Null),
                Error::Protocol("bidi handshake requires non-null request id"),
            )
            .await?;
            return Ok(true);
        }
        if let Some(response) =
            SessionDispatch::validate_bidi(&*self.handler, &request, self.on_session_error.as_ref())
                .await
        {
            self.write_response(response).await?;
            return Ok(true);
        }
        self.await_tasks().await?;
        if self.is_shutting_down() {
            return Ok(false);
        }
        self.write_result(request.id.clone(), Value::Null).await?;
        let stream = self.take_stream().await?;
        let context = BidiRunContext::new(
            self.codec,
            self.timeouts.write_timeout,
            self.shutdown.clone(),
            self.on_session_error.as_ref(),
        );
        SessionDispatch::run_bidi(&*self.handler, request, stream, context).await?;
        Ok(false)
    }

    async fn acquire_permits_or_shutdown(
        &mut self,
    ) -> Result<Option<(OwnedSemaphorePermit, OwnedSemaphorePermit)>, Error> {
        let global = self.global_in_flight.clone();
        let local = self.local_in_flight.clone();
        tokio::select! {
            biased;
            _ = Self::wait_shutdown(&mut self.shutdown) => Ok(None),
            permits = Self::acquire_permits(global, local) => permits.map(Some),
        }
    }

    async fn acquire_permits(
        global_in_flight: Arc<Semaphore>,
        local_in_flight: Arc<Semaphore>,
    ) -> Result<(OwnedSemaphorePermit, OwnedSemaphorePermit), Error> {
        let local = local_in_flight
            .acquire_owned()
            .await
            .map_err(|_| Error::Protocol("server connection in-flight limit closed"))?;
        let global = global_in_flight
            .acquire_owned()
            .await
            .map_err(|_| Error::Protocol("server global in-flight limit closed"))?;
        Ok((global, local))
    }

    async fn take_stream(&mut self) -> Result<BufferedStream<RW>, Error> {
        let reader = self
            .reader
            .take()
            .ok_or(Error::Protocol("missing stream"))?;
        let buffered = reader.buffer().to_vec();
        let reader = reader.into_inner();
        let writer = self
            .writer
            .take()
            .ok_or(Error::Protocol("missing stream"))?;
        let writer = Arc::try_unwrap(writer)
            .map_err(|_| Error::Protocol("stream still has active request writers"))?
            .into_inner();
        let write_half = writer.into_inner();
        Ok(BufferedStream::new(reader.unsplit(write_half), buffered))
    }

    fn reap_finished(&mut self) -> Result<(), Error> {
        while let Some(result) = self.tasks.try_join_next() {
            result.map_err(|_| Error::Protocol("server request task failed"))??;
        }
        Ok(())
    }

    async fn await_tasks(&mut self) -> Result<(), Error> {
        while let Some(result) = self.tasks.join_next().await {
            result.map_err(|_| Error::Protocol("server request task failed"))??;
        }
        Ok(())
    }

    async fn write_result(&mut self, id: Option<Value>, result: Value) -> Result<(), Error> {
        self.write_response(ResponseCodec::success(id, result))
            .await
    }

    async fn write_wire_error(&mut self, id: Option<Value>, error: Error) -> Result<(), Error> {
        self.write_response(ResponseCodec::wire_error(id, error))
            .await
    }

    async fn write_response(&mut self, response: RpcResponse) -> Result<(), Error> {
        let writer = self
            .writer
            .as_ref()
            .cloned()
            .ok_or(Error::Protocol("missing stream"))?;
        ResponseWriter::write_response(&writer, self.codec, self.timeouts.write_timeout, response)
            .await
    }
}
