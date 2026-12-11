//! This crate wraps operating-system TLS streams and checks peer certificates or first-use pins.
//!
//! Pure-Rust modules validate server names, parse leaf DER X.509 certificates and check SHA-256
//! pins. The macOS backend links `Security.framework` and `CoreFoundation.framework` by hand with
//! no extra Rust crate dependencies.
//!
//! # Secrets in memory
//!
//! Plaintext writes pass straight into the OS TLS engine without an extra Rust buffer. Transport
//! error conversions drop custom error payloads and keep only the OS error code or error kind.
//! The operating system TLS context owns session keys and record buffers until the stream drops.
//!
//! # Deadlines
//!
//! Callers own socket read and write timeouts on the underlying transport. A stream that stalls
//! without a timeout blocks until the peer responds or closes the connection.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

mod config;
mod der;
mod error;
mod host;
mod pin;
mod x509;

pub use config::{validate_alpn, Timeouts, TlsConfig};
pub use der::MAX_CERT_DER_BYTES;
pub use error::TlsError;
pub use host::ServerName;
pub use pin::{
    CertPin, InvalidPinHex, MemoryPinStore, PinKind, PinStore, PinTarget, TofuOutcome, TrustPolicy,
};
pub use x509::PeerCert;
