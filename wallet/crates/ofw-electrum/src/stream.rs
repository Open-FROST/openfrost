//! This module defines [`ElectrumStream`] over plaintext TCP or verified `ofw-tls`.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::time::Duration;

use ofw_tls::{PeerCert, TlsStream, TofuOutcome};

use crate::deadline_tcp::DeadlineTcp;
use crate::wire::StreamTimeout;

/// Default bounded write timeout applied while sending TLS `close_notify` on shutdown or drop.
pub(crate) const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// `ElectrumStream` is a connected plaintext TCP or verified `ofw-tls` Electrum byte stream.
pub enum ElectrumStream {
    /// A plaintext TCP connection wrapped with aggregate deadline enforcement.
    Plain(DeadlineTcp),
    /// A verified `ofw-tls` TLS 1.2 session over a deadline-enforced TCP connection.
    Tls(TlsStream<DeadlineTcp>),
}

impl ElectrumStream {
    /// `is_tls` reports whether this stream uses TLS encryption.
    pub fn is_tls(&self) -> bool {
        matches!(self, Self::Tls(_))
    }

    /// `tofu_outcome` returns the TOFU pinning result for TLS sessions, or `NotApplicable`.
    pub fn tofu_outcome(&self) -> TofuOutcome {
        match self {
            Self::Plain(_) => TofuOutcome::NotApplicable,
            Self::Tls(tls) => tls.tofu_outcome(),
        }
    }

    /// `peer_cert` returns the validated peer leaf certificate for TLS sessions.
    pub fn peer_cert(&self) -> Option<&PeerCert> {
        match self {
            Self::Plain(_) => None,
            Self::Tls(tls) => Some(tls.peer_cert()),
        }
    }

    /// `shutdown` closes a TLS session with `close_notify` or shuts down a plain TCP socket.
    pub fn shutdown(&mut self) -> io::Result<()> {
        self.shutdown_with_timeout(DEFAULT_SHUTDOWN_TIMEOUT)
    }

    /// Arms a fresh bounded write deadline before sending TLS `close_notify`.
    pub(crate) fn shutdown_with_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.get_ref().shutdown(Shutdown::Both),
            Self::Tls(tls) => {
                let wait = if timeout.is_zero() {
                    DEFAULT_SHUTDOWN_TIMEOUT
                } else {
                    timeout
                };
                tls.get_mut().set_write_timeout(Some(wait))?;
                let res = tls.shutdown();
                let _ = tls.get_mut().set_write_timeout(None);
                res
            }
        }
    }
}

impl Drop for ElectrumStream {
    fn drop(&mut self) {
        if let Self::Tls(tls) = self {
            let _ = tls
                .get_mut()
                .set_write_timeout(Some(DEFAULT_SHUTDOWN_TIMEOUT));
        }
    }
}

impl Read for ElectrumStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(tcp) => tcp.read(buf),
            Self::Tls(tls) => tls.read(buf),
        }
    }
}

impl Write for ElectrumStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(tcp) => tcp.write(buf),
            Self::Tls(tls) => tls.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.flush(),
            Self::Tls(tls) => tls.flush(),
        }
    }
}

impl StreamTimeout for ElectrumStream {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.set_read_timeout(timeout),
            Self::Tls(tls) => tls.get_mut().set_read_timeout(timeout),
        }
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.set_write_timeout(timeout),
            Self::Tls(tls) => tls.get_mut().set_write_timeout(timeout),
        }
    }
}

impl fmt::Debug for ElectrumStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain(_) => f.write_str("ElectrumStream::Plain(..)"),
            Self::Tls(tls) => f.debug_tuple("ElectrumStream::Tls").field(tls).finish(),
        }
    }
}
