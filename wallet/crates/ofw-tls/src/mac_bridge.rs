//! This module owns heap-pinned SecureTransport I/O bridge state behind a raw pointer.

use std::any::Any;
use std::ffi::c_void;
use std::io::{self, Write};
use std::panic::resume_unwind;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use crate::error::sanitize_io;
use crate::TlsError;

/// Updates a transport's read and write timeouts to the remaining handshake budget.
pub(crate) type TimeoutHook<S> = fn(&mut S, Duration) -> io::Result<()>;

/// `HandshakeDeadline` holds the wall-clock deadline enforced across TCP connect, handshake and
/// verification.
pub(crate) struct HandshakeDeadline<S> {
    pub(crate) deadline: Instant,
    pub(crate) apply: TimeoutHook<S>,
    #[cfg(test)]
    pub(crate) now: fn(&S) -> Instant,
}

impl<S> HandshakeDeadline<S> {
    /// `new` builds a handshake deadline that reads the monotonic system clock.
    pub(crate) fn new(deadline: Instant, apply: TimeoutHook<S>) -> Self {
        Self {
            deadline,
            apply,
            #[cfg(test)]
            now: |_| Instant::now(),
        }
    }

    /// `current_time` returns the active clock reading for `stream`.
    pub(crate) fn current_time(&self, stream: &S) -> Instant {
        #[cfg(test)]
        {
            (self.now)(stream)
        }
        #[cfg(not(test))]
        {
            let _ = stream;
            Instant::now()
        }
    }
}

/// Fails with [`io::ErrorKind::TimedOut`] when an active handshake deadline has elapsed.
pub(crate) fn check_deadline(deadline: Option<Instant>) -> Result<(), TlsError> {
    if let Some(limit) = deadline {
        if Instant::now() >= limit {
            return Err(TlsError::Io(io::Error::from(io::ErrorKind::TimedOut)));
        }
    }
    Ok(())
}

/// `IoBridge` holds the underlying transport and callback error or panic state.
///
/// The bridge handles only ciphertext bytes passed directly between SecureTransport and `stream`.
/// It sits at a stable heap address owned by [`OwnedBridge`] so no `&mut IoBridge<S>` reference
/// aliases across SecureTransport C callbacks.
pub(crate) struct IoBridge<S> {
    pub(crate) stream: S,
    pub(crate) last_error: Option<io::Error>,
    pub(crate) panicked: Option<Box<dyn Any + Send>>,
    pub(crate) poisoned: bool,
    pub(crate) transport_eof: bool,
    pub(crate) handshake_deadline: Option<HandshakeDeadline<S>>,
}

impl<S> IoBridge<S> {
    /// Creates an empty bridge wrapping `stream` with an optional handshake deadline.
    pub(crate) fn new(stream: S, handshake_deadline: Option<HandshakeDeadline<S>>) -> Self {
        Self {
            stream,
            last_error: None,
            panicked: None,
            poisoned: false,
            transport_eof: false,
            handshake_deadline,
        }
    }
}

/// Owns a heap-allocated `IoBridge<S>` via a raw pointer to avoid `Box` aliasing UB across FFI.
///
/// Every caller must drop any `SSLContextRef` referencing this pointer strictly before dropping
/// `OwnedBridge<S>`.
pub(crate) struct OwnedBridge<S>(NonNull<IoBridge<S>>);

// SAFETY: `OwnedBridge<S>` uniquely owns its heap `IoBridge<S>` and is never shared (`!Sync`).
unsafe impl<S: Send> Send for OwnedBridge<S> {}

impl<S> OwnedBridge<S> {
    /// Allocates `IoBridge` on the heap with an optional handshake deadline.
    pub(crate) fn with_deadline(
        stream: S,
        handshake_deadline: Option<HandshakeDeadline<S>>,
    ) -> Self {
        let raw = Box::into_raw(Box::new(IoBridge::new(stream, handshake_deadline)));
        // SAFETY: `Box::into_raw` always returns a non-null heap pointer.
        Self(unsafe { NonNull::new_unchecked(raw) })
    }

    /// Disables the handshake deadline after `SSLHandshake` finishes.
    pub(crate) fn clear_handshake_deadline(&mut self) {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and no C callback is executing.
        unsafe { (*self.0.as_ptr()).handshake_deadline = None };
    }

    /// Returns the opaque connection pointer passed to `SSLSetConnection`.
    pub(crate) fn as_conn_ptr(&self) -> *const c_void {
        self.0.as_ptr().cast()
    }

    /// Borrows the underlying stream while no SecureTransport callback is executing.
    pub(crate) fn stream_ref(&self) -> &S {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and `&self` prevents concurrent FFI.
        unsafe { &(*self.0.as_ptr()).stream }
    }

    /// Mutably borrows the underlying stream while no SecureTransport callback is executing.
    pub(crate) fn stream_mut(&mut self) -> &mut S {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and `&mut self` prevents concurrent FFI.
        unsafe { &mut (*self.0.as_ptr()).stream }
    }

    /// Reports whether an inner stream callback panicked and poisoned the bridge.
    pub(crate) fn is_poisoned(&self) -> bool {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and no C callback is executing.
        unsafe { (*self.0.as_ptr()).poisoned }
    }

    /// Reports whether the underlying transport observed raw EOF.
    pub(crate) fn transport_eof(&self) -> bool {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and no C callback is executing.
        unsafe { (*self.0.as_ptr()).transport_eof }
    }

    /// Clears any stashed callback I/O error before starting a new SecureTransport call.
    pub(crate) fn clear_last_error(&mut self) {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and no C callback is executing.
        unsafe { (*self.0.as_ptr()).last_error = None };
    }

    /// Takes the most recent sanitized I/O error stashed by a callback.
    pub(crate) fn take_error(&mut self) -> Option<io::Error> {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and no C callback is executing.
        unsafe { (*self.0.as_ptr()).last_error.take() }
    }

    /// Resumes any Rust panic caught inside an I/O callback after returning from C.
    pub(crate) fn rethrow_if_panicked(&mut self) {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and no C callback is executing.
        let payload = unsafe { (*self.0.as_ptr()).panicked.take() };
        if let Some(payload) = payload {
            resume_unwind(payload);
        }
    }
}

impl<S: Write> OwnedBridge<S> {
    /// Flushes the underlying transport stream with sanitized errors.
    pub(crate) fn flush_stream(&mut self) -> io::Result<()> {
        // SAFETY: `self.0` points to a live `IoBridge<S>` and no C callback is executing.
        unsafe { (*self.0.as_ptr()).stream.flush() }.map_err(sanitize_io)
    }
}

impl<S> Drop for OwnedBridge<S> {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from `Box::into_raw`, and callers release `SSLContextRef` first.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) };
    }
}
