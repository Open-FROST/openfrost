//! This module bridges Rust `Read` and `Write` streams to SecureTransport I/O callbacks.

use std::any::Any;
use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::error::sanitize_io;

/// `errSecSuccess` from `<Security/SecBase.h>`.
pub(crate) const ERR_SEC_SUCCESS: i32 = 0;
/// `errSecIO` from `<Security/SecBase.h>`.
pub(crate) const ERR_SEC_IO: i32 = -36;
/// `errSSLWouldBlock` from `<Security/SecBase.h>`.
pub(crate) const ERR_SSL_WOULD_BLOCK: i32 = -9803;
/// `errSSLInternal` from `<Security/SecBase.h>`.
pub(crate) const ERR_SSL_INTERNAL: i32 = -9810;
/// `errSSLClosedNoNotify` from `<Security/SecBase.h>`.
pub(crate) const ERR_SSL_CLOSED_NO_NOTIFY: i32 = -9816;
const ERR_SSL_PROTOCOL: i32 = -9800;
const ERR_SSL_CLOSED_ABORT: i32 = -9806;
const ERR_SSL_PEER_BAD_RECORD_MAC: i32 = -9820;
const ERR_SSL_DECRYPTION_FAIL: i32 = -9845;
const ERR_SSL_BAD_RECORD_MAC: i32 = -9846;
const ERR_SSL_RECORD_OVERFLOW: i32 = -9847;
const ERR_SSL_TRANSPORT_RESET: i32 = -9852;
const ERR_SSL_NETWORK_TIMEOUT: i32 = -9853;

/// Maps SecureTransport read or write status codes to sanitized `io::ErrorKind` values.
pub(crate) fn map_ssl_io_error(status: i32) -> io::Error {
    let kind = match status {
        ERR_SSL_WOULD_BLOCK => io::ErrorKind::WouldBlock,
        ERR_SSL_CLOSED_NO_NOTIFY => io::ErrorKind::UnexpectedEof,
        ERR_SSL_CLOSED_ABORT | ERR_SSL_TRANSPORT_RESET => io::ErrorKind::ConnectionReset,
        ERR_SSL_NETWORK_TIMEOUT => io::ErrorKind::TimedOut,
        ERR_SSL_BAD_RECORD_MAC
        | ERR_SSL_PEER_BAD_RECORD_MAC
        | ERR_SSL_DECRYPTION_FAIL
        | ERR_SSL_PROTOCOL
        | ERR_SSL_RECORD_OVERFLOW => io::ErrorKind::InvalidData,
        _ => io::ErrorKind::Other,
    };
    io::Error::from(kind)
}

/// `IoBridge` sits at a stable heap address inside `Box` for `SSLSetConnection`.
///
/// The bridge handles only ciphertext bytes passed directly between SecureTransport and `stream`.
/// It catches panics from `stream` so unwinding never crosses C stack frames.
pub(crate) struct IoBridge<S> {
    pub(crate) stream: S,
    pub(crate) last_error: Option<io::Error>,
    pub(crate) panicked: Option<Box<dyn Any + Send>>,
    pub(crate) poisoned: bool,
    pub(crate) transport_eof: bool,
}

impl<S> IoBridge<S> {
    /// Creates an empty bridge wrapping `stream`.
    pub(crate) fn new(stream: S) -> Self {
        Self {
            stream,
            last_error: None,
            panicked: None,
            poisoned: false,
            transport_eof: false,
        }
    }

    /// Takes the most recent sanitized I/O error stashed by a callback.
    pub(crate) fn take_error(&mut self) -> Option<io::Error> {
        self.last_error.take()
    }

    /// Resumes any Rust panic caught inside an I/O callback after returning from C.
    pub(crate) fn rethrow_if_panicked(&mut self) {
        if let Some(payload) = self.panicked.take() {
            resume_unwind(payload);
        }
    }
}

/// SecureTransport `SSLReadFunc` callback reading ciphertext from `IoBridge<S>`.
///
/// # Safety
///
/// `connection` must point to a live, exclusively accessed `IoBridge<S>`. `data` must point to
/// `*data_length` writable bytes, and `data_length` must be valid for read and write.
pub(crate) unsafe extern "C" fn ssl_read_cb<S: Read>(
    connection: *const c_void,
    data: *mut c_void,
    data_length: *mut usize,
) -> i32 {
    if connection.is_null() || data_length.is_null() {
        return ERR_SSL_INTERNAL;
    }
    // SAFETY: Caller guarantees `data_length` is a valid non-null `usize` pointer.
    let requested = unsafe { *data_length };
    if requested == 0 {
        return ERR_SEC_SUCCESS;
    }
    if data.is_null() {
        // SAFETY: `data_length` is valid for writes.
        unsafe { *data_length = 0 };
        return ERR_SSL_INTERNAL;
    }
    // SAFETY: Caller guarantees `connection` is an exclusively accessed `IoBridge<S>`.
    let bridge = unsafe { &mut *(connection as *mut IoBridge<S>) };
    if bridge.poisoned {
        // SAFETY: `data_length` is valid for writes.
        unsafe { *data_length = 0 };
        return ERR_SSL_INTERNAL;
    }
    // SAFETY: Caller guarantees `data` points to `requested` writable bytes.
    let buf = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), requested) };
    run_read_guarded(bridge, buf, data_length)
}

/// Runs the read loop inside `catch_unwind` so panics never unwind across C frames.
fn run_read_guarded<S: Read>(
    bridge: &mut IoBridge<S>,
    buf: &mut [u8],
    data_length: *mut usize,
) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| read_ciphertext(bridge, buf))) {
        Ok((filled, status)) => {
            // SAFETY: Caller verified `data_length` is valid for writes.
            unsafe { *data_length = filled };
            status
        }
        Err(payload) => {
            bridge.poisoned = true;
            bridge.panicked = Some(payload);
            // SAFETY: Caller verified `data_length` is valid for writes.
            unsafe { *data_length = 0 };
            ERR_SSL_INTERNAL
        }
    }
}

/// Fills `buf` from `bridge.stream`, retrying `Interrupted` and mapping EOF or errors.
fn read_ciphertext<S: Read>(bridge: &mut IoBridge<S>, buf: &mut [u8]) -> (usize, i32) {
    let mut filled = 0usize;
    while filled < buf.len() {
        match bridge.stream.read(&mut buf[filled..]) {
            Ok(0) => {
                bridge.transport_eof = true;
                return (filled, ERR_SSL_CLOSED_NO_NOTIFY);
            }
            Ok(n) => filled += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                bridge.last_error = Some(sanitize_io(err));
                return (filled, ERR_SSL_WOULD_BLOCK);
            }
            Err(err) => {
                bridge.last_error = Some(sanitize_io(err));
                return (filled, ERR_SEC_IO);
            }
        }
    }
    (filled, ERR_SEC_SUCCESS)
}

/// SecureTransport `SSLWriteFunc` callback writing ciphertext to `IoBridge<S>`.
///
/// # Safety
///
/// `connection` must point to a live, exclusively accessed `IoBridge<S>`. `data` must point to
/// `*data_length` readable bytes, and `data_length` must be valid for read and write.
pub(crate) unsafe extern "C" fn ssl_write_cb<S: Write>(
    connection: *const c_void,
    data: *const c_void,
    data_length: *mut usize,
) -> i32 {
    if connection.is_null() || data_length.is_null() {
        return ERR_SSL_INTERNAL;
    }
    // SAFETY: Caller guarantees `data_length` is a valid non-null `usize` pointer.
    let requested = unsafe { *data_length };
    if requested == 0 {
        return ERR_SEC_SUCCESS;
    }
    if data.is_null() {
        // SAFETY: `data_length` is valid for writes.
        unsafe { *data_length = 0 };
        return ERR_SSL_INTERNAL;
    }
    // SAFETY: Caller guarantees `connection` is an exclusively accessed `IoBridge<S>`.
    let bridge = unsafe { &mut *(connection as *mut IoBridge<S>) };
    if bridge.poisoned {
        // SAFETY: `data_length` is valid for writes.
        unsafe { *data_length = 0 };
        return ERR_SSL_INTERNAL;
    }
    // SAFETY: Caller guarantees `data` points to `requested` readable bytes.
    let buf = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), requested) };
    run_write_guarded(bridge, buf, data_length)
}

/// Runs the write loop inside `catch_unwind` so panics never unwind across C frames.
fn run_write_guarded<S: Write>(
    bridge: &mut IoBridge<S>,
    buf: &[u8],
    data_length: *mut usize,
) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| write_ciphertext(bridge, buf))) {
        Ok((written, status)) => {
            // SAFETY: Caller verified `data_length` is valid for writes.
            unsafe { *data_length = written };
            status
        }
        Err(payload) => {
            bridge.poisoned = true;
            bridge.panicked = Some(payload);
            // SAFETY: Caller verified `data_length` is valid for writes.
            unsafe { *data_length = 0 };
            ERR_SSL_INTERNAL
        }
    }
}

/// Writes `buf` to `bridge.stream`, retrying `Interrupted` and preserving partial counts.
fn write_ciphertext<S: Write>(bridge: &mut IoBridge<S>, buf: &[u8]) -> (usize, i32) {
    let mut written = 0usize;
    while written < buf.len() {
        match bridge.stream.write(&buf[written..]) {
            Ok(0) => {
                bridge.last_error = Some(io::Error::from(io::ErrorKind::WriteZero));
                return (written, ERR_SEC_IO);
            }
            Ok(n) => written += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                bridge.last_error = Some(sanitize_io(err));
                return (written, ERR_SSL_WOULD_BLOCK);
            }
            Err(err) => {
                bridge.last_error = Some(sanitize_io(err));
                return (written, ERR_SEC_IO);
            }
        }
    }
    (written, ERR_SEC_SUCCESS)
}
