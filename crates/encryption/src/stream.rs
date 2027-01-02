//! Streaming encryption and decryption adapters with bounded memory use.

use std::io;
use std::pin::Pin;
use std::task::{ready, Context, Poll};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt, AsyncWrite};
use zeroize::Zeroize;

use crate::format::{
    decrypt_chunk, encrypt_chunk, file_key, FormatError, Header, HEADER_LEN, NONCE_LEN, TAG_LEN,
};
use crate::keys::MasterKey;

/// Wraps a writer and encrypts everything written to it in chunks. The header is emitted on the
/// first write; the final partial chunk is sealed on `shutdown()`. Callers must call
/// `shutdown()` (or `tokio::io::AsyncWriteExt::shutdown`) or the last partial chunk is lost.
pub struct EncryptingWriter<W: AsyncWrite + Unpin> {
    inner: W,
    key: [u8; 32],
    header: Header,
    buf: Vec<u8>,
    pending: Vec<u8>,
    pending_off: usize,
    next_chunk: u32,
    bytes_in: u64,
    finished: bool,
}

impl<W: AsyncWrite + Unpin> EncryptingWriter<W> {
    pub fn new(inner: W, master: &MasterKey, chunk_size: u32, plaintext_len: u64) -> Self {
        let header = Header::new(chunk_size, plaintext_len);
        let key = file_key(master, &header.file_id);
        Self {
            inner,
            key,
            header,
            buf: Vec::with_capacity(header.chunk_size as usize),
            pending: header.encode().to_vec(),
            pending_off: 0,
            next_chunk: 0,
            bytes_in: 0,
            finished: false,
        }
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    fn seal(&mut self, final_chunk: bool) -> Result<(), FormatError> {
        if self.buf.is_empty() && !final_chunk {
            return Ok(());
        }
        if final_chunk && self.buf.is_empty() {
            return Ok(());
        }
        let aad = self.header.aad(self.next_chunk);
        let frame = encrypt_chunk(&self.key, &aad, &self.buf)?;
        self.buf.zeroize();
        self.buf.clear();
        self.next_chunk += 1;
        self.pending.extend_from_slice(&frame);
        Ok(())
    }

    fn poll_pending(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.pending_off < self.pending.len() {
            let n = ready!(Pin::new(&mut self.inner).poll_write(cx, &self.pending[self.pending_off..]))?;
            if n == 0 {
                return Poll::Ready(Err(io::Error::new(io::ErrorKind::WriteZero, "short write in encryption sink")));
            }
            self.pending_off += n;
        }
        self.pending.clear();
        self.pending_off = 0;
        Poll::Ready(Ok(()))
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for EncryptingWriter<W> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        if self.finished {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::BrokenPipe, "writer already shut down")));
        }
        ready!(self.poll_pending(cx))?;
        let cap = self.header.chunk_size as usize;
        let take = (cap - self.buf.len()).min(buf.len());
        self.buf.extend_from_slice(&buf[..take]);
        self.bytes_in += take as u64;
        if self.bytes_in > self.header.plaintext_len {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidInput, "more data written than declared plaintext length")));
        }
        if self.buf.len() == cap {
            let sealed = self.seal(false);
            if let Err(e) = sealed {
                return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())));
            }
            ready!(self.poll_pending(cx))?;
        }
        Poll::Ready(Ok(take))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(self.poll_pending(cx))?;
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if !self.finished {
            if self.bytes_in != self.header.plaintext_len {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("declared {} bytes but wrote {}", self.header.plaintext_len, self.bytes_in),
                )));
            }
            if let Err(e) = self.seal(true) {
                return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())));
            }
            self.finished = true;
        }
        ready!(self.poll_pending(cx))?;
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Pull-side encryptor: wraps a plaintext reader and yields the ciphertext stream
/// (header first). Memory use is bounded to one chunk plus one pending frame.
pub struct EncryptingReader<R: AsyncRead + Unpin> {
    inner: R,
    key: [u8; 32],
    header: Header,
    buf: Vec<u8>,
    out: Vec<u8>,
    out_off: usize,
    next_chunk: u32,
    bytes_in: u64,
    finished: bool,
}

impl<R: AsyncRead + Unpin> EncryptingReader<R> {
    pub fn new(inner: R, master: &MasterKey, chunk_size: u32, plaintext_len: u64) -> Self {
        let header = Header::new(chunk_size, plaintext_len);
        let key = file_key(master, &header.file_id);
        Self { inner, key, header, buf: Vec::with_capacity(header.chunk_size as usize), out: header.encode().to_vec(), out_off: 0, next_chunk: 0, bytes_in: 0, finished: false }
    }

    /// Continues an interrupted upload: reuses an existing header (same file id and chunk
    /// size) so parts already stored remain valid. Chunks still to be uploaded get fresh nonces.
    pub fn resume(inner: R, master: &MasterKey, header: Header) -> Self {
        let key = file_key(master, &header.file_id);
        Self { inner, key, header, buf: Vec::with_capacity(header.chunk_size as usize), out: Vec::new(), out_off: 0, next_chunk: 0, bytes_in: 0, finished: false }
    }

    pub fn header(&self) -> &Header {
        &self.header
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for EncryptingReader<R> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, out: &mut tokio::io::ReadBuf<'_>) -> Poll<io::Result<()>> {
        loop {
            if self.out_off < self.out.len() {
                let n = (self.out.len() - self.out_off).min(out.remaining());
                out.put_slice(&self.out[self.out_off..self.out_off + n]);
                self.out_off += n;
                if self.out_off == self.out.len() {
                    self.out.clear();
                    self.out_off = 0;
                }
                return Poll::Ready(Ok(()));
            }
            if self.finished {
                return Poll::Ready(Ok(()));
            }
            let cap = self.header.chunk_size as usize;
            while self.buf.len() < cap {
                let mut tmp = vec![0u8; (cap - self.buf.len()).min(256 * 1024)];
                let mut rb = tokio::io::ReadBuf::new(&mut tmp);
                match Pin::new(&mut self.inner).poll_read(cx, &mut rb) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(())) => {
                        let got = rb.filled().len();
                        if got == 0 {
                            break;
                        }
                        self.buf.extend_from_slice(&rb.filled());
                    }
                }
            }
            let full = self.buf.len() == cap;
            let sealed = if full || !self.buf.is_empty() {
                let aad = self.header.aad(self.next_chunk);
                let frame = match encrypt_chunk(&self.key, &aad, &self.buf) {
                    Ok(f) => f,
                    Err(e) => return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string()))),
                };
                self.bytes_in += self.buf.len() as u64;
                self.buf.clear();
                self.next_chunk += 1;
                frame
            } else {
                Vec::new()
            };
            if !full {
                // Source exhausted: this was the final chunk.
                if self.bytes_in != self.header.plaintext_len {
                    return Poll::Ready(Err(io::Error::new(io::ErrorKind::UnexpectedEof, format!("source ended after {} of {} bytes", self.bytes_in, self.header.plaintext_len))));
                }
                self.finished = true;
            }
            self.out = sealed;
            self.out_off = 0;
        }
    }
}

/// Sequential reader that authenticates each chunk before yielding its plaintext.
pub struct DecryptingReader<R: AsyncRead + Unpin> {
    inner: R,
    master: MasterKey,
    key: [u8; 32],
    header: Header,
    plain: Vec<u8>,
    plain_off: usize,
    next_chunk: u64,
    done: bool,
    started: bool,
}

impl<R: AsyncRead + Unpin> DecryptingReader<R> {
    pub fn new(inner: R, master: &MasterKey) -> Self {
        Self { inner, master: MasterKey::from_bytes(*master.expose()), key: [0u8; 32], header: Header::new(1024, 0), plain: Vec::new(), plain_off: 0, next_chunk: 0, done: false, started: false }
    }

    pub fn header(&self) -> Option<&Header> {
        if self.started {
            Some(&self.header)
        } else {
            None
        }
    }

    fn fill(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.done {
            return Poll::Ready(Ok(()));
        }
        if !self.started {
            let mut hb = [0u8; HEADER_LEN];
            ready!(read_exact_poll(&mut self.inner, cx, &mut hb))?;
            self.header = Header::decode(&hb).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
            self.key = file_key(&self.master, &self.header.file_id);
            self.started = true;
        }
        if self.next_chunk >= self.header.chunk_count() {
            self.done = true;
            return Poll::Ready(Ok(()));
        }
        let idx = self.next_chunk as u32;
        let plain_len = self.header.chunk_plain_len(idx) as usize;
        let frame_len = NONCE_LEN + plain_len + TAG_LEN;
        let mut frame = vec![0u8; frame_len];
        ready!(read_exact_poll(&mut self.inner, cx, &mut frame))?;
        let plain = decrypt_chunk(&self.key, &self.header.aad(idx), &frame).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        if plain.len() != plain_len {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, "chunk length mismatch")));
        }
        self.plain = plain;
        self.plain_off = 0;
        self.next_chunk += 1;
        Poll::Ready(Ok(()))
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for DecryptingReader<R> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> Poll<io::Result<()>> {
        if self.plain_off >= self.plain.len() {
            ready!(self.fill(cx))?;
            if self.done && self.plain_off >= self.plain.len() {
                return Poll::Ready(Ok(()));
            }
        }
        let n = (self.plain.len() - self.plain_off).min(buf.remaining());
        buf.put_slice(&self.plain[self.plain_off..self.plain_off + n]);
        self.plain_off += n;
        Poll::Ready(Ok(()))
    }
}

/// Poll-based `read_exact`: fills `buf` completely or reports a truncation error.
fn read_exact_poll<R: AsyncRead + Unpin>(inner: &mut R, cx: &mut Context<'_>, buf: &mut [u8]) -> Poll<io::Result<()>> {
    let mut filled = 0;
    while filled < buf.len() {
        let mut rb = tokio::io::ReadBuf::new(&mut buf[filled..]);
        ready!(Pin::new(&mut *inner).poll_read(cx, &mut rb))?;
        let got = rb.filled().len();
        if got == 0 {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::UnexpectedEof, "encrypted stream truncated")));
        }
        filled += got;
    }
    Poll::Ready(Ok(()))
}

/// Random-access decryption of `[offset, offset+len)` from a seekable ciphertext source.
/// Only the chunks covering the range are read, and each is authenticated before use.
pub async fn decrypt_range<R: AsyncRead + AsyncSeek + Unpin + Send>(
    reader: &mut R,
    master: &MasterKey,
    offset: u64,
    len: u64,
) -> Result<Vec<u8>, FormatError> {
    let mut hb = [0u8; HEADER_LEN];
    reader.rewind().await.map_err(io_err)?;
    reader.read_exact(&mut hb).await.map_err(io_err)?;
    let header = Header::decode(&hb)?;
    if offset >= header.plaintext_len {
        return Ok(Vec::new());
    }
    let len = len.min(header.plaintext_len - offset);
    if len == 0 {
        return Ok(Vec::new());
    }
    let key = file_key(master, &header.file_id);
    let cs = header.chunk_size as u64;
    let first = (offset / cs) as u32;
    let last = ((offset + len - 1) / cs) as u32;
    let mut out = Vec::with_capacity(len as usize);
    for idx in first..=last {
        let start = idx as u64 * cs;
        let plain_len = header.chunk_plain_len(idx);
        let frame_len = NONCE_LEN as u64 + plain_len + TAG_LEN as u64;
        let frame_offset = HEADER_LEN as u64 + idx as u64 * (NONCE_LEN + TAG_LEN) as u64 + start;
        reader.seek(io::SeekFrom::Start(frame_offset)).await.map_err(io_err)?;
        let mut frame = vec![0u8; frame_len as usize];
        reader.read_exact(&mut frame).await.map_err(io_err)?;
        let plain = decrypt_chunk(&key, &header.aad(idx), &frame)?;
        let lo = offset.saturating_sub(start) as usize;
        let hi = (offset + len - start).min(plain_len) as usize;
        out.extend_from_slice(&plain[lo..hi]);
    }
    Ok(out)
}

fn io_err(e: io::Error) -> FormatError {
    FormatError::Io(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    #[tokio::test]
    async fn stream_roundtrip_multi_chunk() {
        let master = MasterKey::generate();
        let data: Vec<u8> = (0..(3 * 70_000usize + 123)).map(|i| (i % 251) as u8).collect();
        let mut sink = Vec::new();
        {
            let mut w = EncryptingWriter::new(&mut sink, &master, 64 * 1024, data.len() as u64);
            for piece in data.chunks(9_999) {
                w.write_all(piece).await.unwrap();
            }
            w.shutdown().await.unwrap();
        }
        let mut r = DecryptingReader::new(sink.as_slice(), &master);
        let mut out = Vec::new();
        r.read_to_end(&mut out).await.unwrap();
        assert_eq!(out, data);
    }

    #[tokio::test]
    async fn range_reads_match_plaintext() {
        let master = MasterKey::generate();
        let data: Vec<u8> = (0..200_000usize).map(|i| (i % 7) as u8).collect();
        let (h, ct) = crate::format::encrypt_bytes(&master, 64 * 1024, &data).unwrap();
        let mut r = std::io::Cursor::new(ct.clone());
        let got = decrypt_range(&mut r, &master, 60_000, 20_000).await.unwrap();
        assert_eq!(got, &data[60_000..80_000]);
        let got = decrypt_range(&mut r, &master, 199_990, 5_000).await.unwrap();
        assert_eq!(got, &data[199_990..]);
        let got = decrypt_range(&mut r, &master, 500_000, 10).await.unwrap();
        assert!(got.is_empty());
        let got = decrypt_range(&mut r, &master, 1_000, 0).await.unwrap();
        assert!(got.is_empty());
        assert_eq!(ct.len() as u64, h.ciphertext_len());
    }

    #[tokio::test]
    async fn modified_chunk_is_rejected() {
        let master = MasterKey::generate();
        let (h, mut ct) = crate::format::encrypt_bytes(&master, 64 * 1024, &vec![1u8; 150_000]).unwrap();
        // Flip a byte inside the second chunk's ciphertext.
        let pos = HEADER_LEN + (NONCE_LEN + 64 * 1024 + TAG_LEN) + NONCE_LEN + 5;
        ct[pos] ^= 0xff;
        let mut r = std::io::Cursor::new(ct);
        let err = decrypt_range(&mut r, &master, 70_000, 10).await.unwrap_err();
        assert!(matches!(err, FormatError::Authentication));
        let _ = h;
    }

    #[tokio::test]
    async fn wrong_key_is_rejected() {
        let a = MasterKey::generate();
        let b = MasterKey::generate();
        let (_, ct) = crate::format::encrypt_bytes(&a, 64 * 1024, b"hello world").unwrap();
        let mut r = std::io::Cursor::new(ct);
        assert!(matches!(decrypt_range(&mut r, &b, 0, 11).await, Err(FormatError::Authentication)));
    }

    #[tokio::test]
    async fn encrypting_reader_matches_encrypt_bytes() {
        let master = MasterKey::generate();
        let data: Vec<u8> = (0..(2 * 70_000usize + 5)).map(|i| (i * 31 % 256) as u8).collect();
        let mut r = EncryptingReader::new(data.as_slice(), &master, 64 * 1024, data.len() as u64);
        let mut got = Vec::new();
        r.read_to_end(&mut got).await.unwrap();
        let (_, expected) = crate::format::encrypt_bytes(&master, 64 * 1024, &data).unwrap();
        assert_eq!(got.len(), expected.len());
        // Header: magic/version/chunk size/length are deterministic; the 16-byte file id and the
        // per-chunk nonces are fresh random material for every stream.
        assert_eq!(&got[..17], &expected[..17]);
        assert_ne!(&got[17..HEADER_LEN], &expected[17..HEADER_LEN]);
        let back = crate::format::decrypt_bytes(&master, &got).unwrap();
        assert_eq!(back, data);
    }

    #[tokio::test]
    async fn encrypting_reader_rejects_short_source() {
        let master = MasterKey::generate();
        let mut r = EncryptingReader::new(&b"short"[..], &master, 64 * 1024, 1000);
        let mut got = Vec::new();
        assert!(r.read_to_end(&mut got).await.is_err());
    }

    #[tokio::test]
    async fn writer_refuses_length_mismatch() {
        let master = MasterKey::generate();
        let mut sink = Vec::new();
        let mut w = EncryptingWriter::new(&mut sink, &master, 64 * 1024, 100);
        w.write_all(&[1u8; 50]).await.unwrap();
        assert!(w.shutdown().await.is_err());
    }
}
