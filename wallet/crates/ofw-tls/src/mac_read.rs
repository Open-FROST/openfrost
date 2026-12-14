//! This module implements macOS TLS plaintext reads, record draining and truncation detection.

use std::io::{self, Read, Write};

use crate::mac_io::{map_ssl_io_error, ERR_SEC_SUCCESS, ERR_SSL_CLOSED_NO_NOTIFY};
use crate::mac_ssl::{SSLGetBufferedReadSize, SSLRead, ERR_SSL_CLOSED_GRACEFUL};
use crate::mac_stream::{MacTlsStream, WriteState};

/// Caps consecutive zero-byte `SSLRead` returns so a peer cannot spin reads indefinitely.
const MAX_EMPTY_RECORDS: u8 = 32;

/// Tracks TLS `close_notify` vs abrupt EOF state across reads without dropping trailing bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadState {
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

impl<S: Read + Write> MacTlsStream<S> {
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

    /// Handles already-closed, shutdown or poisoned read states before touching `SSLRead`.
    fn check_closed_read(&mut self) -> Option<io::Result<usize>> {
        match self.read_state {
            ReadState::CloseNotified => Some(Ok(0)),
            ReadState::PendingUnexpectedEof => {
                self.read_state = ReadState::EofErrored;
                Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof)))
            }
            ReadState::EofErrored => Some(Err(io::Error::from(io::ErrorKind::UnexpectedEof))),
            ReadState::Open if self.io.is_poisoned() => {
                Some(Err(io::Error::from(io::ErrorKind::Other)))
            }
            ReadState::Open if self.write_state != WriteState::Open => {
                Some(Err(io::Error::from(io::ErrorKind::NotConnected)))
            }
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
                    let Ok(extra) = self.buffered_read_size() else {
                        return Ok(first);
                    };
                    if extra == 0 {
                        return Ok(first);
                    }
                    let take = (buf.len() - first).min(extra);
                    let more = self
                        .read_buffered_exact(&mut buf[first..first + take])
                        .unwrap_or(0);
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
        self.io.clear_last_error();
        let mut processed = 0usize;
        // SAFETY: `self.ctx` is live, `dst` has `dst.len()` writable bytes, `processed` is valid,
        // and no `&mut IoBridge<S>` reference is held across `SSLRead`.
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
            || (self.io.transport_eof() && status != ERR_SEC_SUCCESS)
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
            _ if self.io.transport_eof() => {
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
}
