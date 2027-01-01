mod client_stream;
mod error_frame;
mod options;
#[cfg(test)]
mod tests;

pub use options::StreamOptions;

use crate::codec::Codec;
use crate::{Error, JSONRPC_VERSION, RpcRequest, RpcResponse};
use error_frame::{AbortOnDrop, StreamErrorFrame};
use futures_core::Stream;
use futures_util::StreamExt;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// Boxed stream of fallible values shared across generated clients.
pub type BoxStream<'a, T> = Pin<Box<dyn Stream<Item = Result<T, Error>> + Send + 'a>>;
/// Alias for a client-side stream writer.
pub type Writer<T, R> = ClientStreamWriter<T, R>;
/// Alias for a bidirectional reader/writer stream.
pub type ReaderWriter<TIn, TOut> = DuplexStream<TIn, TOut>;

/// Boxes a stream into the crate's shared [`BoxStream`] type.
pub fn boxed<'a, T, S>(stream: S) -> BoxStream<'a, T>
where
    T: Send + 'a,
    S: Stream<Item = Result<T, Error>> + Send + 'a,
{
    Box::pin(stream)
}

/// Builds a stream that polls `fetch` and yields each successful value.
pub fn polling<'a, T, F, Fut>(mut fetch: F, interval: Duration) -> BoxStream<'a, T>
where
    T: Send + 'a,
    F: FnMut() -> Fut + Send + 'a,
    Fut: Future<Output = Result<T, Error>> + Send + 'a,
{
    boxed(async_stream::try_stream! {
        loop {
            let value = fetch().await?;
            yield value;
            tokio::time::sleep(interval).await;
        }
    })
}

/// Async reader over a boxed stream of fallible values.
pub struct Reader<'a, T> {
    inner: BoxStream<'a, T>,
}

impl<'a, T> Reader<'a, T> {
    /// Wraps a boxed stream as a [`Reader`].
    pub fn new(inner: BoxStream<'a, T>) -> Self {
        Self { inner }
    }

    /// Reads the next item, returning `None` at end of stream.
    pub async fn read(&mut self) -> Option<Result<T, Error>> {
        self.inner.next().await
    }

    /// Returns the wrapped boxed stream.
    pub fn into_inner(self) -> BoxStream<'a, T> {
        self.inner
    }
}

/// Serializes client stream writes and tracks the stream response task.
pub struct ClientStreamWriter<T, R> {
    tx: Option<mpsc::Sender<Result<T, Error>>>,
    response: Option<JoinHandle<Result<R, Error>>>,
}

impl<T, R> ClientStreamWriter<T, R> {
    /// Creates a writer from a channel sender and response task.
    pub fn new(tx: mpsc::Sender<Result<T, Error>>, response: JoinHandle<Result<R, Error>>) -> Self {
        Self {
            tx: Some(tx),
            response: Some(response),
        }
    }

    /// Sends one item to the stream writer task.
    pub async fn write(&mut self, item: T) -> Result<(), Error> {
        let tx = self
            .tx
            .as_mut()
            .ok_or(Error::Protocol("stream writer is already closed"))?;
        tx.send(Ok(item))
            .await
            .map_err(|_| Error::Protocol("stream writer is closed"))
    }

    /// Closes the write side and awaits the stream response task.
    pub async fn close(mut self) -> Result<R, Error> {
        let _ = self.tx.take();
        let response = self
            .response
            .take()
            .ok_or(Error::Protocol("stream writer is already closed"))?;
        response
            .await
            .map_err(|_| Error::Protocol("stream response task failed"))?
    }

    /// Closes the write side and aborts the response task.
    pub async fn cancel(mut self) -> Result<(), Error> {
        let _ = self.tx.take();
        if let Some(response) = self.response.take() {
            response.abort();
        }
        Ok(())
    }

    /// Transforms the final response value returned when this writer is closed.
    pub fn map_response<R2, F>(mut self, map: F) -> ClientStreamWriter<T, R2>
    where
        R: Send + 'static,
        R2: Send + 'static,
        F: FnOnce(R) -> Result<R2, Error> + Send + 'static,
    {
        let tx = self.tx.take();
        let response = self.response.take().map(|handle| {
            let inner_abort = handle.abort_handle();
            tokio::spawn(async move {
                let _abort_guard = AbortOnDrop(inner_abort);
                let value = handle
                    .await
                    .map_err(|_| Error::Protocol("stream response task failed"))??;
                map(value)
            })
        });
        ClientStreamWriter { tx, response }
    }
}

impl<T, R> Drop for ClientStreamWriter<T, R> {
    fn drop(&mut self) {
        let _ = self.tx.take();
        if let Some(response) = self.response.take() {
            response.abort();
        }
    }
}

/// Bidirectional stream pairing a writer with a reader.
pub struct DuplexStream<TIn, TOut> {
    writer: ClientStreamWriter<TIn, ()>,
    reader: Reader<'static, TOut>,
}

impl<TIn, TOut> DuplexStream<TIn, TOut> {
    /// Creates a duplex stream from its writer and reader halves.
    pub fn new(writer: ClientStreamWriter<TIn, ()>, reader: Reader<'static, TOut>) -> Self {
        Self { writer, reader }
    }

    /// Writes one item to the peer.
    pub async fn write(&mut self, item: TIn) -> Result<(), Error> {
        self.writer.write(item).await
    }

    /// Reads the next item from the peer.
    pub async fn read(&mut self) -> Option<Result<TOut, Error>> {
        self.reader.read().await
    }

    /// Closes the write side and awaits the response task.
    pub async fn close(self) -> Result<(), Error> {
        self.writer.close().await.map(|_| ())
    }

    /// Closes the write side and aborts the response task.
    pub async fn cancel(self) -> Result<(), Error> {
        self.writer.cancel().await
    }

    /// Splits the stream into its writer and reader halves.
    pub fn into_parts(self) -> (ClientStreamWriter<TIn, ()>, Reader<'static, TOut>) {
        (self.writer, self.reader)
    }
}

/// Opens a server-side bidirectional stream using newline-delimited JSON framing.
pub fn open_bidi_server<S>(io: S) -> ReaderWriter<Value, Value>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_server_with(io, Codec::json())
}

/// Opens a server-side bidirectional stream using length-prefixed MessagePack framing.
#[cfg(feature = "msgpack")]
pub fn open_bidi_server_msgpack<S>(io: S) -> ReaderWriter<Value, Value>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_server_with(io, Codec::msgpack())
}

pub(crate) fn open_bidi_server_with<S>(io: S, codec: Codec) -> ReaderWriter<Value, Value>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_io(io, codec)
}

/// Opens a client-side bidirectional stream using newline-delimited JSON framing.
pub async fn open_bidi_client<S>(io: S, method: &str) -> Result<ReaderWriter<Value, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_client_with(io, method, Codec::json()).await
}

/// Opens a client-side bidirectional stream using length-prefixed MessagePack framing.
#[cfg(feature = "msgpack")]
pub async fn open_bidi_client_msgpack<S>(
    io: S,
    method: &str,
) -> Result<ReaderWriter<Value, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_client_with(io, method, Codec::msgpack()).await
}

pub(super) async fn open_bidi_client_with<S>(
    mut io: S,
    method: &str,
    codec: Codec,
) -> Result<ReaderWriter<Value, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    write_request_line(&mut io, method, Value::Null, codec).await?;
    let (read_half, write_half) = tokio::io::split(io);
    let mut reader = BufReader::new(read_half);
    read_handshake(&mut reader, codec).await?;
    let writer = spawn_stream_writer(write_half, codec);
    let reader = value_reader_buf(reader, codec);
    Ok(ReaderWriter::new(writer, reader))
}

/// Opens a client-side server stream using newline-delimited JSON framing.
pub async fn open_server_stream_client<S>(
    io: S,
    method: &str,
    params: Value,
) -> Result<Reader<'static, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_server_stream_client_with(io, method, params, Codec::json()).await
}

/// Opens a client-side server stream using length-prefixed MessagePack framing.
#[cfg(feature = "msgpack")]
pub async fn open_server_stream_client_msgpack<S>(
    io: S,
    method: &str,
    params: Value,
) -> Result<Reader<'static, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_server_stream_client_with(io, method, params, Codec::msgpack()).await
}

pub(super) async fn open_server_stream_client_with<S>(
    mut io: S,
    method: &str,
    params: Value,
    codec: Codec,
) -> Result<Reader<'static, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    write_request_line(&mut io, method, params, codec).await?;

    let (read_half, _write_half) = tokio::io::split(io);
    let mut reader = BufReader::new(read_half);
    read_handshake(&mut reader, codec).await?;
    Ok(server_stream_reader_buf(reader, codec))
}

fn open_bidi_io<S>(io: S, codec: Codec) -> ReaderWriter<Value, Value>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (read_half, write_half) = tokio::io::split(io);
    let writer = spawn_stream_writer(write_half, codec);
    let reader = value_reader(read_half, codec);
    ReaderWriter::new(writer, reader)
}

pub(super) async fn write_request_line<W>(
    writer: &mut W,
    method: &str,
    params: Value,
    codec: Codec,
) -> Result<(), Error>
where
    W: AsyncWrite + Unpin,
{
    let request = RpcRequest {
        jsonrpc: JSONRPC_VERSION,
        id: 1,
        method,
        params,
    };
    codec.write(writer, &request).await
}

fn value_reader<R>(reader: R, codec: Codec) -> Reader<'static, Value>
where
    R: AsyncRead + Unpin + Send + 'static,
{
    value_reader_buf(BufReader::new(reader), codec)
}

fn value_reader_buf<R>(mut reader: R, codec: Codec) -> Reader<'static, Value>
where
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let reader_stream = boxed(async_stream::try_stream! {
        loop {
            let Some(value) = codec.read::<_, Value>(&mut reader).await? else {
                break;
            };
            yield value;
        }
    });
    Reader::new(reader_stream)
}

fn server_stream_reader_buf<R>(mut reader: R, codec: Codec) -> Reader<'static, Value>
where
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let reader_stream = boxed(async_stream::try_stream! {
        loop {
            let Some(value) = codec.read::<_, Value>(&mut reader).await? else {
                break;
            };
            if let Some(error) = StreamErrorFrame::decode(&value) {
                Err(error)?;
            }
            yield value;
        }
    });
    Reader::new(reader_stream)
}

/// Spawns the background task that serializes stream writes onto `write_half`.
fn spawn_stream_writer<W>(write_half: W, codec: Codec) -> ClientStreamWriter<Value, ()>
where
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (tx, mut rx) = mpsc::channel::<Result<Value, Error>>(32);
    let writer_task = tokio::spawn(async move {
        let mut writer = BufWriter::new(write_half);
        while let Some(item) = rx.recv().await {
            let value = item?;
            codec.write(&mut writer, &value).await?;
        }
        writer.shutdown().await?;
        Ok(())
    });
    ClientStreamWriter::new(tx, writer_task)
}

/// Reads and validates the server's acknowledgement of a stream request.
pub(super) async fn read_handshake<R>(reader: &mut R, codec: Codec) -> Result<(), Error>
where
    R: AsyncBufRead + Unpin,
{
    let Some(response) = codec.read::<_, RpcResponse>(reader).await? else {
        return Err(Error::Protocol("missing stream handshake response"));
    };
    let response_id = response.id.clone();
    response.into_result()?;
    if response_id.as_ref() != Some(&Value::from(1u64)) {
        return Err(Error::Protocol("unexpected stream handshake id"));
    }
    Ok(())
}
