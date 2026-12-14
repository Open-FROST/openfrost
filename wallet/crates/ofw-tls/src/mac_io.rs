//! This module bridges Rust `Read` and `Write` streams to SecureTransport I/O callbacks.

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use crate::error::sanitize_io;
use crate::mac_bridge::IoBridge;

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

/// SecureTransport `SSLReadFunc` callback reading ciphertext from `IoBridge<S>`.
///
/// # Safety
///
/// `connection` must point to a live `IoBridge<S>` allocated by `OwnedBridge` with no outer
/// reference live. `data` must point to `*data_length` writable bytes, and `data_length` must be
/// valid for read and write.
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
    // SAFETY: Caller guarantees `connection` is an exclusively accessed heap `IoBridge<S>`.
    let bridge = unsafe { &mut *(connection as *mut IoBridge<S>) };
    if bridge.poisoned || data.is_null() || requested > isize::MAX as usize {
        // SAFETY: `data_length` is valid for writes.
        unsafe { *data_length = 0 };
        return ERR_SSL_INTERNAL;
    }
    let out = data.cast::<u8>();
    // SAFETY: Caller guarantees `data` points to `requested` (`<= isize::MAX`) writable bytes.
    // Zero-initializing satisfies Rust's `&mut [u8]` validity invariant before calling `S::read`.
    let buf = unsafe {
        std::ptr::write_bytes(out, 0, requested);
        std::slice::from_raw_parts_mut(out, requested)
    };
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
        if let Err(status) = enforce_handshake_deadline(bridge) {
            return (filled, status);
        }
        let remaining = buf.len() - filled;
        match bridge.stream.read(&mut buf[filled..]) {
            Ok(0) => {
                bridge.transport_eof = true;
                return (filled, ERR_SSL_CLOSED_NO_NOTIFY);
            }
            Ok(n) if n > remaining => return invalid_io_count(bridge, filled),
            Ok(n) => filled += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if is_timeout_or_would_block(err.kind()) => {
                return (filled, stash_would_block(bridge, err));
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
/// `connection` must point to a live `IoBridge<S>` allocated by `OwnedBridge` with no outer
/// reference live. `data` must point to `*data_length` readable bytes, and `data_length` must be
/// valid for read and write.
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
    // SAFETY: Caller guarantees `connection` is an exclusively accessed heap `IoBridge<S>`.
    let bridge = unsafe { &mut *(connection as *mut IoBridge<S>) };
    if bridge.poisoned || data.is_null() || requested > isize::MAX as usize {
        // SAFETY: `data_length` is valid for writes.
        unsafe { *data_length = 0 };
        return ERR_SSL_INTERNAL;
    }
    // SAFETY: Caller guarantees `data` points to `requested` (`<= isize::MAX`) readable bytes.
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

/// Writes `buf` to `bridge.stream`, flushes buffered transports and preserves partial counts.
fn write_ciphertext<S: Write>(bridge: &mut IoBridge<S>, buf: &[u8]) -> (usize, i32) {
    let mut written = 0usize;
    while written < buf.len() {
        if let Err(status) = enforce_handshake_deadline(bridge) {
            return (written, status);
        }
        let remaining = buf.len() - written;
        match bridge.stream.write(&buf[written..]) {
            Ok(0) => {
                bridge.last_error = Some(io::Error::from(io::ErrorKind::WriteZero));
                return (written, ERR_SEC_IO);
            }
            Ok(n) if n > remaining => return invalid_io_count(bridge, written),
            Ok(n) => written += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                return (written, stash_would_block(bridge, err));
            }
            Err(err) => {
                bridge.last_error = Some(sanitize_io(err));
                return (written, ERR_SEC_IO);
            }
        }
    }
    match flush_ciphertext(bridge) {
        Ok(()) => (written, ERR_SEC_SUCCESS),
        Err(status) => (written, status),
    }
}

/// Flushes buffered ciphertext so handshakes on buffered `Write` streams cannot stall.
fn flush_ciphertext<S: Write>(bridge: &mut IoBridge<S>) -> Result<(), i32> {
    loop {
        enforce_handshake_deadline(bridge)?;
        match bridge.stream.flush() {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                return Err(stash_would_block(bridge, err));
            }
            Err(err) => {
                bridge.last_error = Some(sanitize_io(err));
                return Err(ERR_SEC_IO);
            }
        }
    }
}

/// Tightens socket read and write timeouts to the remaining aggregate handshake budget.
fn enforce_handshake_deadline<S>(bridge: &mut IoBridge<S>) -> Result<(), i32> {
    let Some(hd) = &bridge.handshake_deadline else {
        return Ok(());
    };
    let remaining = hd
        .deadline
        .saturating_duration_since(hd.current_time(&bridge.stream));
    if remaining < Duration::from_micros(1) {
        bridge.last_error = Some(io::Error::from(io::ErrorKind::TimedOut));
        return Err(ERR_SEC_IO);
    }
    if let Err(err) = (hd.apply)(&mut bridge.stream, remaining) {
        bridge.last_error = Some(sanitize_io(err));
        return Err(ERR_SEC_IO);
    }
    Ok(())
}

/// Stashes a sanitized `WouldBlock` error, upgrading it to `TimedOut` past the handshake deadline.
fn stash_would_block<S>(bridge: &mut IoBridge<S>, err: io::Error) -> i32 {
    let expired = bridge
        .handshake_deadline
        .as_ref()
        .is_some_and(|hd| hd.current_time(&bridge.stream) >= hd.deadline);
    let mapped = if expired {
        io::Error::from(io::ErrorKind::TimedOut)
    } else {
        sanitize_io(err)
    };
    bridge.last_error = Some(mapped);
    ERR_SSL_WOULD_BLOCK
}

/// This stashes `InvalidData` when a stream reports more bytes than requested.
fn invalid_io_count<S>(bridge: &mut IoBridge<S>, verified: usize) -> (usize, i32) {
    bridge.last_error = Some(io::Error::from(io::ErrorKind::InvalidData));
    (verified, ERR_SEC_IO)
}

/// This reports whether an error kind represents a non-blocking wait or socket timeout.
fn is_timeout_or_would_block(kind: io::ErrorKind) -> bool {
    matches!(kind, io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}
