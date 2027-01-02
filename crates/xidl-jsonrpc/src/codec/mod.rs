#[cfg(test)]
mod tests;

use crate::Error;
pub(crate) use crate::transport::DEFAULT_MAX_FRAME_LEN;
use crate::transport::FrameKind;
use serde::Serialize;
use serde::de::DeserializeOwned;
#[cfg(feature = "msgpack")]
use tokio::io::AsyncReadExt;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

/// Frame read error annotated with whether the stream remains synchronized.
pub(crate) enum FrameReadError {
    /// The frame failed to decode or exceeded the limit, but framing stayed aligned.
    Recoverable(Error),
    /// The stream cannot be safely resynchronized and must be closed.
    Fatal(Error),
}

impl FrameReadError {
    pub(crate) fn into_error(self) -> Error {
        match self {
            Self::Recoverable(err) | Self::Fatal(err) => err,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    /// Newline-delimited JSON, as defined by JSON-RPC 2.0.
    Json,
    /// Length-prefixed MessagePack, available with the `msgpack` feature.
    #[cfg(feature = "msgpack")]
    Msgpack,
}

/// Wire codec used to frame JSON-RPC messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Codec {
    encoding: Encoding,
    max_frame_len: usize,
}

impl Codec {
    /// Creates a newline-delimited JSON codec with the default frame limit.
    pub(crate) const fn json() -> Self {
        Self {
            encoding: Encoding::Json,
            max_frame_len: DEFAULT_MAX_FRAME_LEN,
        }
    }

    /// Creates a length-prefixed MessagePack codec with the default frame limit.
    #[cfg(feature = "msgpack")]
    pub(crate) const fn msgpack() -> Self {
        Self {
            encoding: Encoding::Msgpack,
            max_frame_len: DEFAULT_MAX_FRAME_LEN,
        }
    }

    /// Switches the wire encoding to MessagePack while preserving the frame limit.
    #[cfg(feature = "msgpack")]
    pub(crate) const fn with_msgpack(mut self) -> Self {
        self.encoding = Encoding::Msgpack;
        self
    }

    /// Sets the maximum accepted wire-frame payload size, in bytes.
    pub(crate) const fn with_max_frame_len(mut self, max_frame_len: usize) -> Self {
        self.max_frame_len = if max_frame_len == 0 { 1 } else { max_frame_len };
        self
    }

    /// Returns the configured maximum accepted wire-frame payload size, in bytes.
    pub(crate) const fn max_frame_len(self) -> usize {
        self.max_frame_len
    }

    const fn max_drain_len(self) -> usize {
        self.max_frame_len
    }

    /// Returns the payload kind expected by message-oriented transports.
    pub(crate) const fn frame_kind(self) -> FrameKind {
        match self.encoding {
            Encoding::Json => FrameKind::Text,
            #[cfg(feature = "msgpack")]
            Encoding::Msgpack => FrameKind::Binary,
        }
    }

    /// Encodes `value` into a framed byte buffer without performing I/O.
    pub(crate) fn encode<T>(self, value: &T) -> Result<Vec<u8>, Error>
    where
        T: Serialize,
    {
        match self.encoding {
            Encoding::Json => self.encode_json_line(value),
            #[cfg(feature = "msgpack")]
            Encoding::Msgpack => self.encode_msgpack_frame(value),
        }
    }

    /// Writes `value` to `writer` using this codec's framing.
    pub(crate) async fn write<W, T>(self, writer: &mut W, value: &T) -> Result<(), Error>
    where
        W: AsyncWrite + Unpin,
        T: Serialize,
    {
        let frame = self.encode(value)?;
        writer.write_all(&frame).await?;
        writer.flush().await?;
        Ok(())
    }

    /// Reads the next value from `reader`, returning `None` on a clean EOF.
    pub(crate) async fn read<R, T>(self, reader: &mut R) -> Result<Option<T>, Error>
    where
        R: AsyncBufRead + Unpin,
        T: DeserializeOwned,
    {
        self.read_framed(reader)
            .await
            .map_err(FrameReadError::into_error)
    }

    /// Reads the next value and classifies whether framing remained aligned on error.
    pub(crate) async fn read_framed<R, T>(self, reader: &mut R) -> Result<Option<T>, FrameReadError>
    where
        R: AsyncBufRead + Unpin,
        T: DeserializeOwned,
    {
        match self.encoding {
            Encoding::Json => self.read_json_line(reader).await,
            #[cfg(feature = "msgpack")]
            Encoding::Msgpack => self.read_msgpack_frame(reader).await,
        }
    }

    fn encode_json_line<T>(self, value: &T) -> Result<Vec<u8>, Error>
    where
        T: Serialize,
    {
        let mut payload = serde_json::to_vec(value)?;
        if payload.len() > self.max_frame_len {
            return Err(Error::FrameTooLarge {
                max: self.max_frame_len,
                framing: "json",
            });
        }
        payload.push(b'\n');
        Ok(payload)
    }

    async fn read_json_line<R, T>(self, reader: &mut R) -> Result<Option<T>, FrameReadError>
    where
        R: AsyncBufRead + Unpin,
        T: DeserializeOwned,
    {
        let mut buf = Vec::new();
        loop {
            let step = {
                let available = reader
                    .fill_buf()
                    .await
                    .map_err(|err| FrameReadError::Fatal(Error::from(err)))?;
                if available.is_empty() {
                    if buf.is_empty() {
                        return Ok(None);
                    }
                    let value = serde_json::from_slice(&buf)
                        .map_err(|err| FrameReadError::Recoverable(Error::from(err)))?;
                    return Ok(Some(value));
                }
                match available.iter().position(|byte| *byte == b'\n') {
                    Some(index) => {
                        if buf.len().saturating_add(index) > self.max_frame_len {
                            ReadStep::OversizedLine(index + 1)
                        } else {
                            buf.extend_from_slice(&available[..index]);
                            ReadStep::Line(index + 1)
                        }
                    }
                    None => {
                        if buf.len().saturating_add(available.len()) > self.max_frame_len {
                            ReadStep::Oversized
                        } else {
                            buf.extend_from_slice(available);
                            ReadStep::Chunk(available.len())
                        }
                    }
                }
            };
            match step {
                ReadStep::Line(consumed) => {
                    reader.consume(consumed);
                    let value = serde_json::from_slice(&buf)
                        .map_err(|err| FrameReadError::Recoverable(Error::from(err)))?;
                    return Ok(Some(value));
                }
                ReadStep::OversizedLine(consumed) => {
                    reader.consume(consumed);
                    return Err(FrameReadError::Recoverable(Error::FrameTooLarge {
                        max: self.max_frame_len,
                        framing: "json",
                    }));
                }
                ReadStep::Chunk(consumed) => reader.consume(consumed),
                ReadStep::Oversized => {
                    let resynced = self
                        .drain_to_newline(reader, buf.len())
                        .await
                        .map_err(FrameReadError::Fatal)?;
                    let err = Error::FrameTooLarge {
                        max: self.max_frame_len,
                        framing: "json",
                    };
                    return if resynced {
                        Err(FrameReadError::Recoverable(err))
                    } else {
                        Err(FrameReadError::Fatal(err))
                    };
                }
            }
        }
    }

    /// Drains an oversized JSON line up to and including its terminating newline.
    ///
    /// `already_buffered` accounts for bytes already consumed from `reader`
    /// into the line buffer before the frame exceeded `max_frame_len`, keeping
    /// the total recoverable payload budget at `max_frame_len + max_drain_len`
    /// regardless of underlying `BufReader` chunk boundaries.
    async fn drain_to_newline<R>(
        self,
        reader: &mut R,
        already_buffered: usize,
    ) -> Result<bool, Error>
    where
        R: AsyncBufRead + Unpin,
    {
        let total_budget = self.max_frame_len.saturating_add(self.max_drain_len());
        let mut remaining_budget = total_budget.saturating_sub(already_buffered);
        loop {
            let (consumed, finished, exceeded) = {
                let available = reader.fill_buf().await?;
                if available.is_empty() {
                    return Ok(true);
                }
                match available.iter().position(|byte| *byte == b'\n') {
                    Some(index) => {
                        if index > remaining_budget {
                            (0, false, true)
                        } else {
                            (index + 1, true, false)
                        }
                    }
                    None => {
                        let len = available.len();
                        if len > remaining_budget {
                            (0, false, true)
                        } else {
                            (len, false, false)
                        }
                    }
                }
            };
            if exceeded {
                return Ok(false);
            }
            reader.consume(consumed);
            if finished {
                return Ok(true);
            }
            remaining_budget = remaining_budget.saturating_sub(consumed);
        }
    }

    #[cfg(feature = "msgpack")]
    fn encode_msgpack_frame<T>(self, value: &T) -> Result<Vec<u8>, Error>
    where
        T: Serialize,
    {
        let mut payload = Vec::new();
        let mut serializer = rmp_serde::Serializer::new(&mut payload).with_struct_map();
        value.serialize(&mut serializer)?;
        if payload.len() > self.max_frame_len {
            return Err(Error::FrameTooLarge {
                max: self.max_frame_len,
                framing: "msgpack",
            });
        }
        let len = u32::try_from(payload.len()).map_err(|_| Error::FrameTooLarge {
            max: u32::MAX as usize,
            framing: "msgpack",
        })?;
        let mut frame = Vec::with_capacity(4 + payload.len());
        frame.extend_from_slice(&len.to_be_bytes());
        frame.extend_from_slice(&payload);
        Ok(frame)
    }

    #[cfg(feature = "msgpack")]
    async fn read_msgpack_frame<R, T>(self, reader: &mut R) -> Result<Option<T>, FrameReadError>
    where
        R: AsyncBufRead + Unpin,
        T: DeserializeOwned,
    {
        let mut len = [0_u8; 4];
        let mut first = [0_u8; 1];
        let n = reader
            .read(&mut first)
            .await
            .map_err(|err| FrameReadError::Fatal(Error::from(err)))?;
        if n == 0 {
            return Ok(None);
        }
        len[0] = first[0];
        reader
            .read_exact(&mut len[1..])
            .await
            .map_err(|err| FrameReadError::Fatal(Error::from(err)))?;
        let payload_len = u32::from_be_bytes(len) as usize;
        if payload_len > self.max_frame_len {
            let err = Error::FrameTooLarge {
                max: self.max_frame_len,
                framing: "msgpack",
            };
            if payload_len > self.max_frame_len.saturating_add(self.max_drain_len()) {
                return Err(FrameReadError::Fatal(err));
            }
            let drained_complete = Self::drain_msgpack_payload(reader, payload_len)
                .await
                .map_err(FrameReadError::Fatal)?;
            return if drained_complete {
                Err(FrameReadError::Recoverable(err))
            } else {
                Err(FrameReadError::Fatal(err))
            };
        }
        let mut payload = vec![0_u8; payload_len];
        reader
            .read_exact(&mut payload)
            .await
            .map_err(|err| FrameReadError::Fatal(Error::from(err)))?;
        let value = rmp_serde::from_slice(&payload)
            .map_err(|err| FrameReadError::Recoverable(Error::from(err)))?;
        Ok(Some(value))
    }

    /// Consumes `len` bytes from `reader`, returning `Ok(false)` on premature EOF.
    #[cfg(feature = "msgpack")]
    async fn drain_msgpack_payload<R>(reader: &mut R, len: usize) -> Result<bool, Error>
    where
        R: AsyncBufRead + Unpin,
    {
        let mut remaining = len;
        while remaining > 0 {
            let consumed = {
                let available = reader.fill_buf().await?;
                if available.is_empty() {
                    return Ok(false);
                }
                available.len().min(remaining)
            };
            reader.consume(consumed);
            remaining -= consumed;
        }
        Ok(true)
    }
}

/// Outcome of inspecting one buffered chunk while reading a JSON line.
enum ReadStep {
    /// The chunk ended at a newline within the frame limit.
    Line(usize),
    /// The chunk contained the terminating newline, but the line exceeded the limit.
    OversizedLine(usize),
    /// The chunk contained no newline; the value is the number of bytes to consume.
    Chunk(usize),
    /// The frame already exceeds the maximum length; drain to the next newline.
    Oversized,
}
