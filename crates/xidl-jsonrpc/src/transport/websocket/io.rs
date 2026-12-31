use futures_core::Stream as _;
use futures_util::Sink;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio_tungstenite::tungstenite::Message;

use super::super::FrameKind;
use super::super::tls_config::io_other;

/// Adapts a WebSocket stream to the byte-stream transport traits.
pub struct WebSocketIo<S> {
    ws: tokio_tungstenite::WebSocketStream<S>,
    frame_kind: FrameKind,
    read_buf: Vec<u8>,
    read_offset: usize,
    write_buf: Vec<u8>,
}

impl<S> WebSocketIo<S> {
    /// Wraps a WebSocket using UTF-8 text framing.
    pub fn new(ws: tokio_tungstenite::WebSocketStream<S>) -> Self {
        Self::with_frame_kind(ws, FrameKind::Text)
    }

    /// Wraps a WebSocket using the selected payload framing.
    pub fn with_frame_kind(
        ws: tokio_tungstenite::WebSocketStream<S>,
        frame_kind: FrameKind,
    ) -> Self {
        Self {
            ws,
            frame_kind,
            read_buf: Vec::new(),
            read_offset: 0,
            write_buf: Vec::new(),
        }
    }

    fn push_incoming_message(&mut self, message: Message) -> std::io::Result<bool> {
        match (self.frame_kind, message) {
            (FrameKind::Text, Message::Text(text)) => {
                if !text.is_empty() {
                    self.read_buf.extend_from_slice(text.as_bytes());
                    if !self.read_buf.ends_with(b"\n") {
                        self.read_buf.push(b'\n');
                    }
                }
                Ok(true)
            }
            (FrameKind::Text, Message::Binary(_)) => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "websocket text framing rejected binary frame",
            )),
            (FrameKind::Binary, Message::Binary(data)) => {
                self.read_buf.extend_from_slice(data.as_ref());
                Ok(true)
            }
            (FrameKind::Binary, Message::Text(_)) => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "websocket binary framing rejected text frame",
            )),
            (_, Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => Ok(true),
            (_, Message::Close(_)) => Ok(false),
        }
    }

    fn encode_outgoing_message(&self, payload: Vec<u8>) -> std::io::Result<Message> {
        match self.frame_kind {
            FrameKind::Text => match String::from_utf8(payload) {
                Ok(text) => Ok(Message::Text(text.into())),
                Err(err) => Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("websocket text framing received non-utf8 payload: {err}"),
                )),
            },
            FrameKind::Binary => Ok(Message::Binary(payload.into())),
        }
    }
}

impl<S> AsyncRead for WebSocketIo<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        loop {
            let remaining = &self.read_buf[self.read_offset..];
            if !remaining.is_empty() {
                let n = remaining.len().min(buf.remaining());
                buf.put_slice(&remaining[..n]);
                self.read_offset += n;
                if self.read_offset == self.read_buf.len() {
                    self.read_buf.clear();
                    self.read_offset = 0;
                }
                return Poll::Ready(Ok(()));
            }

            match Pin::new(&mut self.ws).poll_next(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Some(Ok(message))) => match self.push_incoming_message(message) {
                    Ok(true) => {}
                    Ok(false) => return Poll::Ready(Ok(())),
                    Err(err) => return Poll::Ready(Err(err)),
                },
                Poll::Ready(Some(Err(err))) => return Poll::Ready(Err(io_other(err))),
                Poll::Ready(None) => return Poll::Ready(Ok(())),
            }
        }
    }
}

impl<S> AsyncWrite for WebSocketIo<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    fn poll_write(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.write_buf.extend_from_slice(data);
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if !self.write_buf.is_empty() {
            let payload = std::mem::take(&mut self.write_buf);
            match Pin::new(&mut self.ws).poll_ready(cx) {
                Poll::Pending => {
                    self.write_buf = payload;
                    return Poll::Pending;
                }
                Poll::Ready(Ok(())) => {}
                Poll::Ready(Err(err)) => {
                    self.write_buf = payload;
                    return Poll::Ready(Err(io_other(err)));
                }
            }
            let message = match self.encode_outgoing_message(payload) {
                Ok(message) => message,
                Err(err) => return Poll::Ready(Err(err)),
            };
            if let Err(err) = Pin::new(&mut self.ws).start_send(message) {
                return Poll::Ready(Err(io_other(err)));
            }
        }
        match Pin::new(&mut self.ws).poll_flush(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(())) => Poll::Ready(Ok(())),
            Poll::Ready(Err(err)) => Poll::Ready(Err(io_other(err))),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if !self.write_buf.is_empty() {
            match self.as_mut().poll_flush(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(err)) => return Poll::Ready(Err(err)),
                Poll::Ready(Ok(())) => {}
            }
        }
        match Pin::new(&mut self.ws).poll_close(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(())) => Poll::Ready(Ok(())),
            Poll::Ready(Err(err)) => Poll::Ready(Err(io_other(err))),
        }
    }
}
