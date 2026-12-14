//! This crate wraps operating-system TLS streams and checks peer certificates or first-use pins.
//!
//! Pure-Rust modules validate server names, parse leaf DER X.509 certificates and check SHA-256
//! pins. The macOS backend links `Security.framework` and `CoreFoundation.framework` by hand with
//! no extra Rust crate dependencies.
//!
//! # Platform requirements
//!
//! The macOS backend requires macOS 12.0 or later because it calls `SecTrustCopyCertificateChain`.
//! macOS builds must set `MACOSX_DEPLOYMENT_TARGET` to `12.0` or higher.
//!
//! # Secrets in memory
//!
//! Plaintext writes pass straight into the OS TLS engine without an extra Rust buffer. Transport
//! error conversions drop custom error payloads and keep only the OS error code or error kind.
//! The operating system TLS context owns session keys and record buffers until the stream drops.
//!
//! # Deadlines
//!
//! [`connect_tcp`] enforces [`Timeouts::connect`] across TCP connect, the TLS handshake,
//! trust evaluation and pin lookup. Synchronous OS trust calls and [`PinStore`] callbacks cannot
//! stop mid-call, so the deadline is rechecked between stages. Once TOFU commits a first-use pin,
//! [`connect_tcp`] does not convert that completed handshake into a timeout error. After the
//! handshake finishes, [`Timeouts::read`] and [`Timeouts::write`] apply to each socket syscall.
//! Callers needing an aggregate deadline can update socket timeouts via [`TlsStream::get_mut`] or
//! wrap a custom stream for [`connect`].

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

mod config;
mod der;
mod error;
mod host;
#[cfg(target_os = "macos")]
mod mac_bridge;
#[cfg(target_os = "macos")]
mod mac_cf;
#[cfg(target_os = "macos")]
mod mac_io;
#[cfg(all(test, target_os = "macos"))]
mod mac_io_tests;
#[cfg(target_os = "macos")]
mod mac_read;
#[cfg(target_os = "macos")]
mod mac_ssl;
#[cfg(target_os = "macos")]
mod mac_stream;
#[cfg(all(test, target_os = "macos"))]
mod mac_tests;
#[cfg(target_os = "macos")]
mod mac_trust;
mod pin;
mod x509;

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

pub use config::{validate_alpn, Timeouts, TlsConfig};
pub use der::MAX_CERT_DER_BYTES;
pub use error::TlsError;
pub use host::ServerName;
pub use pin::{
    CertPin, InvalidPinHex, MemoryPinStore, PinKind, PinStore, PinTarget, TofuOutcome, TrustPolicy,
};
pub use x509::PeerCert;

/// `TlsStream` wraps an underlying byte stream in a verified operating-system TLS 1.2 session.
///
/// Writes pass caller plaintext straight into the OS TLS engine without Rust buffering. If
/// SecureTransport accepts bytes before a transport write fails, `Write::write` returns that
/// count. The stream then returns the deferred error on the next write, flush or shutdown. Any
/// failed write closes the session for both reads and writes without further underlying I/O.
/// Reads report a peer TCP close without TLS `close_notify` as [`io::ErrorKind::UnexpectedEof`].
/// There is no `into_inner` method. [`TlsStream::get_ref`] and [`TlsStream::get_mut`] exist only
/// for transport control such as timeout updates, never for raw byte I/O on a live TLS session.
pub struct TlsStream<S> {
    #[cfg(target_os = "macos")]
    inner: mac_stream::MacTlsStream<S>,
    #[cfg(not(target_os = "macos"))]
    never: std::convert::Infallible,
    #[cfg(not(target_os = "macos"))]
    _stream: std::marker::PhantomData<S>,
}

/// `connect` completes a client TLS handshake over `stream` using `config`.
///
/// On macOS this locks TLS 1.2 with six PFS AEAD ECDHE suites and disables renegotiation or
/// session resumption. It disables AIA network fetches and commits TOFU pins only after
/// `Finished`.
///
/// # Errors
///
/// Configuration, certificate, pin, ALPN, handshake or transport failures return [`TlsError`].
pub fn connect<S: Read + Write>(
    stream: S,
    config: TlsConfig<'_>,
) -> Result<TlsStream<S>, TlsError> {
    #[cfg(target_os = "macos")]
    {
        let inner = mac_stream::MacTlsStream::connect(stream, config)?;
        Ok(TlsStream { inner })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (stream, config);
        Err(TlsError::UnsupportedPlatform)
    }
}

/// `connect_tcp` opens a TCP socket to `addr` and completes a TLS handshake within `timeouts`.
///
/// [`Timeouts::connect`] bounds both TCP connect and the full TLS handshake as one wall-clock
/// deadline. Once established, [`Timeouts::read`] and [`Timeouts::write`] govern socket syscalls.
///
/// # Errors
///
/// Invalid configuration, TCP connect or timeout errors, and TLS handshake errors return
/// [`TlsError`].
pub fn connect_tcp(
    addr: SocketAddr,
    timeouts: Timeouts,
    config: TlsConfig<'_>,
) -> Result<TlsStream<TcpStream>, TlsError> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (addr, timeouts, config);
        Err(TlsError::UnsupportedPlatform)
    }
    #[cfg(target_os = "macos")]
    connect_tcp_macos(addr, timeouts, config)
}

#[cfg(target_os = "macos")]
fn connect_tcp_macos(
    addr: SocketAddr,
    timeouts: Timeouts,
    config: TlsConfig<'_>,
) -> Result<TlsStream<TcpStream>, TlsError> {
    config.validate()?;
    let deadline = Instant::now()
        .checked_add(timeouts.connect)
        .ok_or_else(|| TlsError::Io(io::Error::from(io::ErrorKind::InvalidInput)))?;
    let tcp = TcpStream::connect_timeout(&addr, timeouts.connect)?;
    tcp.set_read_timeout(timeouts.read)?;
    tcp.set_write_timeout(timeouts.write)?;
    let hook = mac_bridge::HandshakeDeadline {
        deadline,
        apply: apply_tcp_handshake_timeout,
    };
    let mut inner = mac_stream::MacTlsStream::connect_with_deadline(tcp, config, Some(hook))?;
    inner.get_mut().set_read_timeout(timeouts.read)?;
    inner.get_mut().set_write_timeout(timeouts.write)?;
    if !matches!(inner.tofu_outcome(), TofuOutcome::PinnedFirstUse(_)) {
        mac_bridge::check_deadline(Some(deadline))?;
    }
    Ok(TlsStream { inner })
}

#[cfg(target_os = "macos")]
fn apply_tcp_handshake_timeout(tcp: &mut TcpStream, remaining: Duration) -> io::Result<()> {
    tcp.set_read_timeout(Some(remaining))?;
    tcp.set_write_timeout(Some(remaining))
}

impl<S> TlsStream<S> {
    /// `peer_cert` returns the validated leaf DER certificate and digests sent by the peer.
    pub fn peer_cert(&self) -> &PeerCert {
        #[cfg(target_os = "macos")]
        {
            self.inner.peer_cert()
        }
        #[cfg(not(target_os = "macos"))]
        match self.never {}
    }

    /// `tofu_outcome` reports whether TOFU matched an existing pin or recorded a first-use pin.
    pub fn tofu_outcome(&self) -> TofuOutcome {
        #[cfg(target_os = "macos")]
        {
            self.inner.tofu_outcome()
        }
        #[cfg(not(target_os = "macos"))]
        match self.never {}
    }

    /// `negotiated_alpn` returns the ALPN protocol selected by the server, if any.
    pub fn negotiated_alpn(&self) -> Option<&str> {
        #[cfg(target_os = "macos")]
        {
            self.inner.negotiated_alpn()
        }
        #[cfg(not(target_os = "macos"))]
        match self.never {}
    }

    /// `get_ref` borrows the underlying transport stream.
    pub fn get_ref(&self) -> &S {
        #[cfg(target_os = "macos")]
        {
            self.inner.get_ref()
        }
        #[cfg(not(target_os = "macos"))]
        match self.never {}
    }

    /// `get_mut` mutably borrows the underlying transport stream for control calls like timeouts.
    ///
    /// Callers must not issue raw reads or writes through this reference on a live TLS session.
    pub fn get_mut(&mut self) -> &mut S {
        #[cfg(target_os = "macos")]
        {
            self.inner.get_mut()
        }
        #[cfg(not(target_os = "macos"))]
        match self.never {}
    }
}

impl<S: Read + Write> TlsStream<S> {
    /// `shutdown` sends TLS `close_notify`, closes the full session and flushes the transport.
    ///
    /// SecureTransport does not support a write-only half-close. Subsequent reads fail with
    /// [`io::ErrorKind::NotConnected`] unless the peer already sent `close_notify`.
    pub fn shutdown(&mut self) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            self.inner.shutdown()
        }
        #[cfg(not(target_os = "macos"))]
        match self.never {}
    }
}

impl<S: Read + Write> Read for TlsStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(target_os = "macos")]
        {
            self.inner.read_plaintext(buf)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = buf;
            match self.never {}
        }
    }
}

impl<S: Read + Write> Write for TlsStream<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        #[cfg(target_os = "macos")]
        {
            self.inner.write_plaintext(buf)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = buf;
            match self.never {}
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            self.inner.flush_transport()
        }
        #[cfg(not(target_os = "macos"))]
        match self.never {}
    }
}

impl<S> fmt::Debug for TlsStream<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(target_os = "macos")]
        {
            f.debug_struct("TlsStream")
                .field("server_name", self.inner.server_name())
                .field("tofu_outcome", &self.inner.tofu_outcome())
                .field("closed", &self.inner.is_closed())
                .finish()
        }
        #[cfg(not(target_os = "macos"))]
        {
            f.debug_struct("TlsStream").finish_non_exhaustive()
        }
    }
}
