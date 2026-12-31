mod buffered_stream;
mod response;
#[cfg(test)]
mod tests;

use crate::codec::{Codec, FrameReadError};
use crate::{Error, Handler, JSONRPC_VERSION, RpcResponse};
use serde_json::Value;
use std::sync::Arc;
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader, BufWriter, ReadHalf, WriteHalf,
};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;

use buffered_stream::BufferedStream;
use response::ResponseCodec;

pub(crate) const DEFAULT_MAX_IN_FLIGHT_PER_CONNECTION: usize = 64;
pub(crate) const DEFAULT_MAX_BATCH_SIZE: usize = 128;

/// Concurrency and batching limits applied to a [`ServerSession`].
#[derive(Clone)]
pub(crate) struct SessionLimits {
    global_in_flight: Arc<Semaphore>,
    max_in_flight_per_connection: usize,
    max_batch_size: usize,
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

/// A parsed JSON-RPC request with the id separated from the payload.
struct ParsedRequest {
    id: Option<Value>,
    method: String,
    params: Value,
}

/// A request that failed structural validation.
struct InvalidRequest {
    id: Option<Value>,
    reason: &'static str,
}

pub(crate) struct ServerSession<RW, H> {
    reader: Option<BufReader<ReadHalf<RW>>>,
    writer: Option<Arc<Mutex<BufWriter<WriteHalf<RW>>>>>,
    handler: Arc<H>,
    codec: Codec,
    local_in_flight: Arc<Semaphore>,
    global_in_flight: Arc<Semaphore>,
    max_batch_size: usize,
    tasks: JoinSet<Result<(), Error>>,
}

impl<RW, H> ServerSession<RW, H>
where
    H: Handler + 'static,
    RW: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    pub(crate) fn with_limits(stream: RW, handler: H, codec: Codec, limits: SessionLimits) -> Self {
        let (read_half, write_half) = tokio::io::split(stream);
        Self {
            reader: Some(BufReader::new(read_half)),
            writer: Some(Arc::new(Mutex::new(BufWriter::new(write_half)))),
            handler: Arc::new(handler),
            codec,
            local_in_flight: Arc::new(Semaphore::new(limits.max_in_flight_per_connection)),
            global_in_flight: limits.global_in_flight,
            max_batch_size: limits.max_batch_size,
            tasks: JoinSet::new(),
        }
    }

    pub(crate) async fn run(&mut self) -> Result<(), Error> {
        loop {
            if !self.wait_for_next_frame().await? {
                break;
            }
            let Some(reader) = self.reader.as_mut() else {
                break;
            };
            let value = match self.codec.read_framed::<_, Value>(reader).await {
                Ok(Some(value)) => value,
                Ok(None) => break,
                Err(FrameReadError::Recoverable(err)) => {
                    self.write_wire_error(None, err).await?;
                    continue;
                }
                Err(FrameReadError::Fatal(err)) if matches!(err, Error::FrameTooLarge { .. }) => {
                    self.write_wire_error(None, err).await?;
                    break;
                }
                Err(FrameReadError::Fatal(err)) => return Err(err),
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

    /// Waits for bytes on `reader` while reaping finished request tasks.
    ///
    /// `fill_buf()` does not consume buffered bytes when cancelled by `select!`,
    /// keeping framing intact while still noticing task failures on idle streams.
    async fn wait_for_next_frame(&mut self) -> Result<bool, Error> {
        self.reap_finished()?;
        let Some(reader) = self.reader.as_mut() else {
            return Ok(false);
        };
        loop {
            tokio::select! {
                buffered = reader.fill_buf() => {
                    return Ok(!buffered?.is_empty());
                }
                Some(result) = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    result.map_err(|_| Error::Protocol("server request task failed"))??;
                }
            }
        }
    }

    fn is_valid_id(value: &Value) -> bool {
        value.is_null() || value.is_string() || value.is_number()
    }

    fn valid_echo_id(map: &serde_json::Map<String, Value>) -> Option<Value> {
        map.get("id")
            .filter(|value| Self::is_valid_id(value))
            .cloned()
    }

    fn parse_request(value: Value) -> Result<ParsedRequest, InvalidRequest> {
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
        let Some(method) = map
            .remove("method")
            .and_then(|value| value.as_str().map(str::to_string))
        else {
            return Err(InvalidRequest {
                id: Self::valid_echo_id(&map),
                reason: "missing method",
            });
        };
        let id = map.remove("id");
        let params = map.remove("params").unwrap_or(Value::Null);
        Ok(ParsedRequest { id, method, params })
    }

    async fn handle_value(&mut self, value: Value) -> Result<bool, Error> {
        match Self::parse_request(value) {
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
        let (global, local) =
            Self::acquire_permits(self.global_in_flight.clone(), self.local_in_flight.clone())
                .await?;
        let Some(writer) = self.writer.as_ref().cloned() else {
            return Err(Error::Protocol("missing stream"));
        };
        let handler = self.handler.clone();
        let codec = self.codec;
        self.tasks.spawn(async move {
            let _permits = (global, local);
            let responses = Self::process_batch(handler, items).await;
            if responses.is_empty() {
                return Ok(());
            }
            Self::write_responses_to(&writer, codec, responses).await
        });
        Ok(true)
    }

    async fn process_batch(handler: Arc<H>, items: Vec<Value>) -> Vec<RpcResponse> {
        let mut responses = Vec::with_capacity(items.len());
        for item in items {
            let request = match Self::parse_request(item) {
                Ok(request) => request,
                Err(invalid) => {
                    responses.push(ResponseCodec::wire_error(
                        invalid.id,
                        Error::Protocol(invalid.reason),
                    ));
                    continue;
                }
            };
            if handler.accepts_bidi(&request.method) {
                if request.id.is_some() {
                    responses.push(ResponseCodec::wire_error(
                        request.id,
                        Error::Protocol("bidi method not allowed in batch"),
                    ));
                }
                continue;
            }
            let response = match handler.handle(&request.method, request.params).await {
                Ok(value) => ResponseCodec::success(request.id, value),
                Err(err) => ResponseCodec::handler_error(request.id, err),
            };
            if response.id.is_some() {
                responses.push(response);
            }
        }
        responses
    }

    async fn handle_request(&mut self, request: ParsedRequest) -> Result<bool, Error> {
        if self.handler.accepts_bidi(&request.method) {
            if let Err(error) = self
                .handler
                .validate_bidi(&request.method, &request.params)
                .await
            {
                if request.id.is_some() {
                    self.write_handler_error(request.id, error).await?;
                }
                return Ok(true);
            }
            self.await_tasks().await?;
            if request.id.is_some() {
                self.write_result(request.id, Value::Null).await?;
            }
            let stream = self.take_stream().await?;
            let bidi = crate::stream::open_bidi_server_with(stream, self.codec);
            self.handler
                .handle_bidi(&request.method, request.params, bidi)
                .await?;
            return Ok(false);
        }

        let (global, local) =
            Self::acquire_permits(self.global_in_flight.clone(), self.local_in_flight.clone())
                .await?;
        let Some(writer) = self.writer.as_ref().cloned() else {
            return Err(Error::Protocol("missing stream"));
        };
        let handler = self.handler.clone();
        let codec = self.codec;
        self.tasks.spawn(async move {
            let _permits = (global, local);
            let response = match handler.handle(&request.method, request.params).await {
                Ok(value) => ResponseCodec::success(request.id, value),
                Err(error) => ResponseCodec::handler_error(request.id, error),
            };
            if response.id.is_some() {
                Self::write_response_to(&writer, codec, response).await?;
            }
            Ok(())
        });
        Ok(true)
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

    async fn write_handler_error(&mut self, id: Option<Value>, error: Error) -> Result<(), Error> {
        self.write_response(ResponseCodec::handler_error(id, error))
            .await
    }

    async fn write_response(&mut self, response: RpcResponse) -> Result<(), Error> {
        let writer = self
            .writer
            .as_ref()
            .cloned()
            .ok_or(Error::Protocol("missing stream"))?;
        Self::write_response_to(&writer, self.codec, response).await
    }

    async fn write_response_to(
        stream: &Arc<Mutex<BufWriter<WriteHalf<RW>>>>,
        codec: Codec,
        response: RpcResponse,
    ) -> Result<(), Error> {
        let mut stream = stream.lock().await;
        codec.write(&mut *stream, &response).await
    }

    async fn write_responses_to(
        stream: &Arc<Mutex<BufWriter<WriteHalf<RW>>>>,
        codec: Codec,
        responses: Vec<RpcResponse>,
    ) -> Result<(), Error> {
        let mut stream = stream.lock().await;
        codec.write(&mut *stream, &responses).await
    }
}
