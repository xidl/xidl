mod client_stream;
mod error_frame;
mod handshake;
mod options;
#[cfg(test)]
mod tests;
mod writer;

pub use options::StreamOptions;
pub use writer::ClientStreamWriter;

pub(crate) use writer::SharedStreamWriter;

use crate::Error;
use crate::codec::Codec;
use futures_core::Stream;
use futures_util::StreamExt;
use handshake::{HandshakeRequest, StreamHandshake, StreamReaderFactory};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, BufReader, WriteHalf};
use tokio::sync::watch;
use writer::{ShutdownSignal, StreamWriterTask, WriterTaskConfig};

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

/// Bidirectional stream pairing a writer with a reader.
pub struct DuplexStream<TIn, TOut> {
    writer: ClientStreamWriter<TIn, ()>,
    reader: Reader<'static, TOut>,
    shutdown: Option<watch::Receiver<bool>>,
}

impl<TIn, TOut> DuplexStream<TIn, TOut> {
    /// Creates a duplex stream from its writer and reader halves.
    pub fn new(writer: ClientStreamWriter<TIn, ()>, reader: Reader<'static, TOut>) -> Self {
        Self {
            writer,
            reader,
            shutdown: None,
        }
    }

    pub(super) fn with_shutdown(
        writer: ClientStreamWriter<TIn, ()>,
        reader: Reader<'static, TOut>,
        shutdown: Option<watch::Receiver<bool>>,
    ) -> Self {
        Self {
            writer,
            reader,
            shutdown,
        }
    }

    /// Writes one item to the peer.
    pub async fn write(&mut self, item: TIn) -> Result<(), Error> {
        self.writer.write(item).await
    }

    /// Reads the next item from the peer.
    pub async fn read(&mut self) -> Option<Result<TOut, Error>> {
        self.reader.read().await
    }

    /// Returns a future that resolves when the owning server initiates graceful
    /// shutdown, or pends forever when this stream has no shutdown signal.
    pub fn wait_shutdown(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut signal = ShutdownSignal::new(self.shutdown.clone());
        async move {
            signal.wait().await;
        }
    }

    /// Returns whether the owning server has initiated graceful shutdown.
    pub fn is_shutting_down(&self) -> bool {
        self.shutdown.as_ref().is_some_and(|rx| *rx.borrow())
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

/// Server-side stream configuration passed from [`ServerSession`](crate::Server) when opening a bidi stream.
pub(crate) struct ServerBidiConfig {
    pub(crate) codec: Codec,
    pub(crate) write_timeout: Option<Duration>,
    pub(crate) shutdown: Option<watch::Receiver<bool>>,
}

/// Opens a server-side bidirectional stream paired with its shared writer for panic recovery.
pub(crate) struct ServerBidiStream;

impl ServerBidiStream {
    pub(crate) fn open<S>(
        io: S,
        config: ServerBidiConfig,
    ) -> (ReaderWriter<Value, Value>, SharedStreamWriter<WriteHalf<S>>)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (read_half, write_half) = tokio::io::split(io);
        let (writer, shared_writer) = StreamWriterTask::spawn(
            write_half,
            WriterTaskConfig {
                codec: config.codec,
                write_timeout: config.write_timeout,
                shutdown: config.shutdown.clone(),
            },
        );
        let reader = StreamReaderFactory::value_reader(
            BufReader::new(read_half),
            config.codec,
            config.shutdown.clone(),
        );
        let duplex = DuplexStream::with_shutdown(writer, reader, config.shutdown);
        (duplex, shared_writer)
    }
}

/// Opens a server-side bidirectional stream using newline-delimited JSON framing.
pub fn open_bidi_server<S>(io: S) -> ReaderWriter<Value, Value>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_server_with(io, StreamOptions::new())
}

/// Opens a server-side bidirectional stream using length-prefixed MessagePack framing.
#[cfg(feature = "msgpack")]
pub fn open_bidi_server_msgpack<S>(io: S) -> ReaderWriter<Value, Value>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_server_with(io, StreamOptions::new().with_msgpack())
}

pub(crate) fn open_bidi_server_with<S>(io: S, options: StreamOptions) -> ReaderWriter<Value, Value>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (duplex, _shared) = ServerBidiStream::open(
        io,
        ServerBidiConfig {
            codec: options.codec(),
            write_timeout: options.write_timeout(),
            shutdown: None,
        },
    );
    duplex
}

/// Opens a client-side bidirectional stream using newline-delimited JSON framing.
pub async fn open_bidi_client<S>(io: S, method: &str) -> Result<ReaderWriter<Value, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    open_bidi_client_with(io, method, StreamOptions::new()).await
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
    open_bidi_client_with(io, method, StreamOptions::new().with_msgpack()).await
}

pub(super) async fn open_bidi_client_with<S>(
    io: S,
    method: &str,
    options: StreamOptions,
) -> Result<ReaderWriter<Value, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (reader, write_half) =
        StreamHandshake::exchange(io, HandshakeRequest::new(method, Value::Null), options).await?;
    let (writer, _shared) = StreamWriterTask::spawn(
        write_half,
        WriterTaskConfig {
            codec: options.codec(),
            write_timeout: options.write_timeout(),
            shutdown: None,
        },
    );
    let reader = StreamReaderFactory::value_reader(reader, options.codec(), None);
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
    open_server_stream_client_with(io, method, params, StreamOptions::new()).await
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
    open_server_stream_client_with(io, method, params, StreamOptions::new().with_msgpack()).await
}

pub(super) async fn open_server_stream_client_with<S>(
    io: S,
    method: &str,
    params: Value,
    options: StreamOptions,
) -> Result<Reader<'static, Value>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (reader, _write_half) =
        StreamHandshake::exchange(io, HandshakeRequest::new(method, params), options).await?;
    Ok(StreamReaderFactory::server_stream_reader(
        reader,
        options.codec(),
    ))
}

#[cfg(test)]
pub(super) fn value_reader<R>(reader: R, codec: Codec) -> Reader<'static, Value>
where
    R: AsyncRead + Unpin + Send + 'static,
{
    StreamReaderFactory::value_reader(BufReader::new(reader), codec, None)
}
