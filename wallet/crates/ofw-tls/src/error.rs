//! This module defines [`TlsError`] and sanitizes inner transport errors.

#![forbid(unsafe_code)]

use std::fmt;
use std::io;

use crate::CertPin;

/// This is why a TLS handshake or configuration call failed.
///
/// Transport errors in [`TlsError::Io`] keep only the OS error code or the [`io::ErrorKind`],
/// dropping any custom error payload so secret bytes never leak into logs. Callers that return a
/// message from a custom pin store must also keep secrets out of that text.
#[derive(Debug)]
pub enum TlsError {
    /// The server name isn't a valid DNS hostname or IP literal.
    InvalidServerName,
    /// An ALPN entry is empty, over 255 bytes, non-ASCII, or the list holds more than 8 entries.
    InvalidAlpn,
    /// The peer sent no certificate during the handshake.
    NoPeerCertificate,
    /// The peer's leaf certificate failed bounded DER X.509 structure parsing.
    MalformedCertificate,
    /// The peer's certificate validity window starts after the verification time.
    CertificateNotYetValid {
        /// This is the certificate's `notBefore` time, in Unix seconds.
        not_before: u64,
        /// This is the verification clock, in Unix seconds.
        now: u64,
    },
    /// The peer's certificate validity window ended before the verification time.
    CertificateExpired {
        /// This is the certificate's `notAfter` time, in Unix seconds.
        not_after: u64,
        /// This is the verification clock, in Unix seconds.
        now: u64,
    },
    /// The operating system rejected the certificate chain or its hostname binding.
    UntrustedCertificate {
        /// This is the platform trust or security status code.
        status: i32,
    },
    /// The peer certificate did not match the expected pinned digest.
    PinMismatch {
        /// This is the pinned leaf or SPKI digest that was required.
        expected: CertPin,
        /// This is the actual SHA-256 digest of the peer's leaf certificate DER bytes.
        actual_leaf_sha256: [u8; 32],
        /// This is the actual SHA-256 digest of the peer's `SubjectPublicKeyInfo` DER bytes.
        actual_spki_sha256: [u8; 32],
    },
    /// The peer negotiated an ALPN protocol outside the requested list.
    AlpnMismatch,
    /// The operating system TLS engine failed during setup or the handshake.
    Handshake {
        /// This is the platform TLS status code.
        status: i32,
    },
    /// The caller's pin store returned an error while reading or recording a pin.
    PinStore(String),
    /// The underlying transport failed. Only the OS error code or kind survives.
    Io(io::Error),
    /// This target operating system has no TLS backend in this crate.
    UnsupportedPlatform,
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidServerName => f.write_str("the server name isn't valid"),
            Self::InvalidAlpn => f.write_str("the ALPN protocol list isn't valid"),
            Self::NoPeerCertificate => f.write_str("the peer sent no certificate"),
            Self::MalformedCertificate => f.write_str("the peer certificate isn't valid DER X.509"),
            Self::CertificateNotYetValid { not_before, now } => {
                fmt_validity(f, "starts", *not_before, "after", *now)
            }
            Self::CertificateExpired { not_after, now } => {
                fmt_validity(f, "expired", *not_after, "before", *now)
            }
            Self::UntrustedCertificate { status } => {
                fmt_status(f, "OS rejected the peer certificate", *status)
            }
            Self::PinMismatch { .. } => f.write_str("the peer certificate didn't match the pin"),
            Self::AlpnMismatch => f.write_str("the peer selected an unexpected ALPN protocol"),
            Self::Handshake { status } => fmt_status(f, "TLS handshake failed", *status),
            Self::PinStore(reason) => write!(f, "the pin store failed, because {reason}"),
            Self::Io(error) => write!(f, "the transport failed, because {error}"),
            Self::UnsupportedPlatform => f.write_str("this platform has no OS TLS backend"),
        }
    }
}

/// Formats a platform status error in ASD-STE100 prose.
fn fmt_status(f: &mut fmt::Formatter<'_>, label: &str, status: i32) -> fmt::Result {
    write!(f, "the {label} with status {status}")
}

/// Formats a certificate validity window failure in ASD-STE100 prose.
fn fmt_validity(
    f: &mut fmt::Formatter<'_>,
    verb: &str,
    bound: u64,
    relation: &str,
    now: u64,
) -> fmt::Result {
    write!(
        f,
        "the peer certificate {verb} at Unix time {bound}, {relation} {now}"
    )
}

impl std::error::Error for TlsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for TlsError {
    /// This drops any custom payload from `error` and keeps only the OS error code or kind.
    fn from(error: io::Error) -> Self {
        Self::Io(sanitize_io(error))
    }
}

/// `sanitize_io` strips any custom error payload so callers never leak request or stream bytes.
pub(crate) fn sanitize_io(error: io::Error) -> io::Error {
    let sanitized = match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::from(error.kind()),
    };
    drop(error);
    sanitized
}
