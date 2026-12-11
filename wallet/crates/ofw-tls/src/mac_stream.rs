//! This module owns the macOS TLS stream lifetime, read framing and write passthrough.

use std::io::{self, Read, Write};

use crate::error::sanitize_io;
use crate::mac_cf::CfOwned;
use crate::mac_io::{map_ssl_io_error, IoBridge, ERR_SEC_SUCCESS, ERR_SSL_CLOSED_NO_NOTIFY};
use crate::mac_ssl::{
    commit_tofu, create_client_context, read_negotiated_alpn, resolve_verify_time, run_handshake,
    SSLClose, SSLGetBufferedReadSize, SSLRead, SSLWrite, ERR_SSL_CLOSED_GRACEFUL,
};
use crate::{PeerCert, ServerName, TlsConfig, TlsError, TofuOutcome};

/// Caps consecutive empty TLS application records so a hostile peer can't spin a read forever.
const MAX_EMPTY_RECORDS: u8 = 32;

/// Tracks TLS `close_notify` vs abrupt EOF state across reads without dropping trailing bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadState {
    Open,
    CloseNotified,
    PendingUnexpectedEof,
    EofErrored,
}

/// One step returned by `raw_ssl_read`.
enum ReadStep {
    Bytes(usize),
    Empty,
    Eof,
}

/// macOS `Security.framework` TLS stream owning `SSLContextRef` and a heap-pinned `IoBridge`.
pub(crate) struct MacTlsStream<S> {
    // SAFETY: `ctx` stores a raw pointer to `*self.io` via `SSLSetConnection`. Rust drops struct
    // fields in declaration order, so `ctx` MUST precede `io` to guarantee `CFRelease(ctx)` runs
    // before `Box<IoBridge<S>>` is freed.
    ctx: CfOwned,
    io: Box<IoBridge<S>>,
    server_name: ServerName,
    peer_cert: PeerCert,
    tofu_outcome: TofuOutcome,
    negotiated_alpn: Option<String>,
    read_state: ReadState,
    write_closed: bool,
}

// SAFETY: `SSLContextRef` has no thread affinity when exclusively owned (`!Sync`), and every
// inner stream call happens through `&mut self`.
unsafe impl<S: Send> Send for MacTlsStream<S> {}

impl<S> Drop for MacTlsStream<S> {
    fn drop(&mut self) {
        if !self.write_closed && !self.io.poisoned {
            self.write_closed = true;
            // SAFETY: `self.ctx` and `self.io` are live; callbacks catch panics and never unwind.
            let _ = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
        }
    }
}

impl<S> MacTlsStream<S> {
    pub(crate) fn server_name(&self) -> &ServerName {
        &self.server_name
    }

    pub(crate) fn peer_cert(&self) -> &PeerCert {
        &self.peer_cert
    }

    pub(crate) fn tofu_outcome(&self) -> TofuOutcome {
        self.tofu_outcome
    }

    pub(crate) fn negotiated_alpn(&self) -> Option<&str> {
        self.negotiated_alpn.as_deref()
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.write_closed || self.read_state != ReadState::Open
    }

    pub(crate) fn get_ref(&self) -> &S {
        &self.io.stream
    }

    pub(crate) fn get_mut(&mut self) -> &mut S {
        &mut self.io.stream
    }
}

impl<S: Read + Write> MacTlsStream<S> {
    /// Opens a hardened TLS 1.2 client session over `stream`, verifying trust and pins.
    pub(crate) fn connect(stream: S, mut config: TlsConfig<'_>) -> Result<Self, TlsError> {
        config.validate()?;
        let now_unix = resolve_verify_time(config.verify_time_unix)?;
        // SAFETY: `io` is declared before `ctx`, so on any early error return Rust drops `ctx`
        // (`CFRelease`) strictly before freeing `Box<IoBridge<S>>`.
        let mut io = Box::new(IoBridge::new(stream));
        let ctx = create_client_context(&mut io, &config)?;
        let verified = run_handshake(&ctx, &mut io, &config, now_unix)?;
        let negotiated_alpn = read_negotiated_alpn(&ctx, &config.alpn)?;
        let tofu_outcome = commit_tofu(verified.tofu_stage, &mut config.trust)?;
        Ok(Self {
            ctx,
            io,
            server_name: config.server_name,
            peer_cert: verified.peer_cert,
            tofu_outcome,
            negotiated_alpn,
            read_state: ReadState::Open,
            write_closed: false,
        })
    }

    /// Sends TLS `close_notify` and flushes the underlying stream.
    pub(crate) fn shutdown(&mut self) -> io::Result<()> {
        if self.write_closed || self.io.poisoned {
            return Ok(());
        }
        self.write_closed = true;
        self.io.last_error = None;
        // SAFETY: `self.ctx` and `self.io` are live and exclusively accessed.
        let status = unsafe { SSLClose(self.ctx.as_mut_ptr()) };
        self.io.rethrow_if_panicked();
        if status == ERR_SEC_SUCCESS || status == ERR_SSL_CLOSED_GRACEFUL {
            return self.io.stream.flush().map_err(sanitize_io);
        }
        Err(self.finish_io_error(status))
    }

    /// Reads decrypted plaintext while preserving trailing bytes before `close_notify` or EOF.
    pub(crate) fn read_plaintext(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(done) = self.check_closed_read() {
            return done;
        }
        let buffered = self.buffered_read_size()?;
        if buffered > 0 {
            let take = buf.len().min(buffered);
            return self.read_buffered_exact(&mut buf[..take]);
        }
        self.read_fresh_record(buf)
    }

    /// Writes caller plaintext directly into `SSLWrite` with zero Rust plaintext buffering.
    pub(crate) fn write_plaintext(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.write_closed {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        if self.io.poisoned {
            return Err(io::Error::from(io::ErrorKind::Other));
        }
        self.io.last_error = None;
        let mut processed = 0usize;
        // SAFETY: `self.ctx` is live, `buf` has `buf.len()` readable bytes, and `processed` is valid.
        let status = unsafe {
            SSLWrite(
                self.ctx.as_mut_ptr(),
                buf.as_ptr().cast(),
                buf.len(),
                &mut processed,
            )
        };
        self.io.rethrow_if_panicked();
        if processed > 0 || status == ERR_SEC_SUCCESS {
            return Ok(processed);
        }
        Err(self.finish_io_error(status))
    }

    /// Flushes the underlying transport stream with sanitized errors.
    pub(crate) fn flush_transport(&mut self) -> io::Result<()> {
        if self.io.poisoned {
            return Err(io::Error::from(io::ErrorKind::Other));
        }
        self.io.stream.flush().map_err(sanitize_io)
    }

    /// Handles already-closed or poisoned read states before touching `SSLRead`.
    fn check_closed_read(&mut self) -> Option<io::Result<usize>> {
        match self.read_state {
            ReadState::CloseNotified => Some(Ok(0)),
            ReadState::PendingUnexpectedEof => {
                self.read_state = ReadState::EofErrored;
                Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof)))
            }
            ReadState::EofErrored => Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof))),
            ReadState::Open if self.io.poisoned => Some(Err(io::Error::from(io::ErrorKind::Other))),
            ReadState::Open => None,
        }
    }

    /// Reads one TLS record without blocking for a second record, then drains decrypted bytes.
    fn read_fresh_record(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        for _ in 0..MAX_EMPTY_RECORDS {
            match self.raw_ssl_read(&mut buf[..1])? {
                ReadStep::Empty => continue,
                ReadStep::Eof => return Ok(0),
                ReadStep::Bytes(first) => {
                    if buf.len() == 1 {
                        return Ok(first);
                    }
                    let extra = self.buffered_read_size()?;
                    if extra == 0 {
                        return Ok(first);
                    }
                    let take = (buf.len() - first).min(extra);
                    let more = self.read_buffered_exact(&mut buf[first..first + take])?;
                    return Ok(first + more);
                }
            }
        }
        Err(io::Error::from(io::ErrorKind::InvalidData))
    }

    /// Drains already-decrypted bytes from SecureTransport's internal read buffer.
    fn read_buffered_exact(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        match self.raw_ssl_read(dst)? {
            ReadStep::Bytes(n) => Ok(n),
            ReadStep::Empty | ReadStep::Eof => Ok(0),
        }
    }

    /// Executes one `SSLRead` call and checks `processed > 0` before interpreting close status.
    fn raw_ssl_read(&mut self, dst: &mut [u8]) -> io::Result<ReadStep> {
        self.io.last_error = None;
        let mut processed = 0usize;
        // SAFETY: `self.ctx` is live, `dst` has `dst.len()` writable bytes, and `processed` is valid.
        let status = unsafe {
            SSLRead(
                self.ctx.as_mut_ptr(),
                dst.as_mut_ptr().cast(),
                dst.len(),
                &mut processed,
            )
        };
        self.io.rethrow_if_panicked();
        if processed > 0 {
            self.latch_close_state(status);
            return Ok(ReadStep::Bytes(processed));
        }
        self.map_zero_read(status)
    }

    /// Latches `close_notify` or missing-notify EOF when trailing bytes arrived with close status.
    fn latch_close_state(&mut self, status: i32) {
        if status == ERR_SSL_CLOSED_GRACEFUL {
            self.read_state = ReadState::CloseNotified;
        } else if status == ERR_SSL_CLOSED_NO_NOTIFY
            || (self.io.transport_eof && status != ERR_SEC_SUCCESS)
        {
            self.read_state = ReadState::PendingUnexpectedEof;
        }
    }

    /// Interprets a zero-byte `SSLRead` return status.
    fn map_zero_read(&mut self, status: i32) -> io::Result<ReadStep> {
        match status {
            ERR_SEC_SUCCESS => Ok(ReadStep::Empty),
            ERR_SSL_CLOSED_GRACEFUL => {
                self.read_state = ReadState::CloseNotified;
                Ok(ReadStep::Eof)
            }
            ERR_SSL_CLOSED_NO_NOTIFY => {
                self.read_state = ReadState::EofErrored;
                Err(io::Error::from(io::ErrorKind::UnexpectedEof))
            }
            _ if self.io.transport_eof => {
                self.read_state = ReadState::EofErrored;
                Err(io::Error::from(io::ErrorKind::UnexpectedEof))
            }
            _ => Err(self.finish_io_error(status)),
        }
    }

    /// Queries how many decrypted plaintext bytes are ready in SecureTransport without I/O.
    fn buffered_read_size(&mut self) -> io::Result<usize> {
        let mut available = 0usize;
        // SAFETY: `self.ctx` is a valid `SSLContextRef` and `available` is a valid output pointer.
        let status = unsafe { SSLGetBufferedReadSize(self.ctx.as_mut_ptr(), &mut available) };
        if status == ERR_SEC_SUCCESS {
            Ok(available)
        } else {
            Err(map_ssl_io_error(status))
        }
    }

    /// Returns the stashed sanitized stream error or maps the SecureTransport status.
    fn finish_io_error(&mut self, status: i32) -> io::Error {
        self.io
            .take_error()
            .unwrap_or_else(|| map_ssl_io_error(status))
    }
}
