use std::{
    io,
    pin::Pin,
    task::{Context, Poll, ready},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf};

/// A stream that remembers what has been read from it, so that it can be handed
/// on as if untouched.
pub struct Tape<S> {
    stream: S,
    read: Vec<u8>,
    position: usize,
    recording: bool,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Tape<S> {
    pub fn new(stream: S) -> Self {
        Self { stream, read: Vec::new(), position: 0, recording: true }
    }

    pub async fn peek(&mut self) -> io::Result<u8> {
        let first = self.read_u8().await?;
        self.position = 0;
        Ok(first)
    }

    /// Plays everything again from the start, then carries on unrecorded.
    pub fn rewind(mut self) -> Self {
        self.position = 0;
        self.recording = false;
        self
    }

    pub fn stop(&mut self) {
        self.recording = false;
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Tape<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        if this.position < this.read.len() {
            let rest = &this.read[this.position..];
            let count = rest.len().min(buf.remaining());
            buf.put_slice(&rest[..count]);
            this.position += count;
            return Poll::Ready(Ok(()));
        }
        let before = buf.filled().len();
        ready!(Pin::new(&mut this.stream).poll_read(cx, buf))?;
        if this.recording {
            this.read.extend_from_slice(&buf.filled()[before..]);
            this.position = this.read.len();
        } else if !this.read.is_empty() {
            this.read = Vec::new();
            this.position = 0;
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Tape<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
