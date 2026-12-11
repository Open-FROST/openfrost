//! This module holds TLS connection settings and socket timeout defaults.

#![forbid(unsafe_code)]

use std::time::Duration;

use crate::{ServerName, TlsError, TrustPolicy};

/// At most 8 ALPN protocol names may be configured per connection.
const MAX_ALPN_ENTRIES: usize = 8;

/// RFC 7301 encodes each ALPN protocol length in one byte, up to 255 bytes.
const MAX_ALPN_LEN: usize = 255;

/// Default TCP connect timeout is 10 seconds.
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Default socket read and write timeout is 15 seconds.
const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(15);

/// `Timeouts` configures connect, handshake, read and write timeouts for TCP TLS connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// This bounds TCP connect and the full TLS handshake together. The default is 10 seconds.
    pub connect: Duration,
    /// This bounds each post-handshake socket read syscall. The default is 15 seconds.
    pub read: Option<Duration>,
    /// This bounds each post-handshake socket write syscall. The default is 15 seconds.
    pub write: Option<Duration>,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: DEFAULT_CONNECT_TIMEOUT,
            read: Some(DEFAULT_IO_TIMEOUT),
            write: Some(DEFAULT_IO_TIMEOUT),
        }
    }
}

/// `TlsConfig` holds the peer identity, trust policy, ALPN list and optional verification clock.
#[derive(Debug)]
pub struct TlsConfig<'a> {
    /// This is the peer DNS name or IP address for SNI and certificate matching.
    pub server_name: ServerName,
    /// This selects OS roots, custom roots, exact pinning or TOFU.
    pub trust: TrustPolicy<'a>,
    /// These are optional RFC 7301 ALPN protocol names in client preference order.
    pub alpn: Vec<String>,
    /// This overrides the current Unix clock for deterministic certificate time tests.
    pub verify_time_unix: Option<u64>,
}

impl<'a> TlsConfig<'a> {
    /// `new` creates a TLS configuration with no ALPN protocols and the system clock.
    pub fn new(server_name: ServerName, trust: TrustPolicy<'a>) -> Self {
        Self {
            server_name,
            trust,
            alpn: Vec::new(),
            verify_time_unix: None,
        }
    }

    /// `with_alpn` validates and attaches RFC 7301 ALPN protocol names.
    ///
    /// # Errors
    ///
    /// An empty entry, a non-ASCII entry, an entry over 255 bytes or more than 8 entries give
    /// [`TlsError::InvalidAlpn`].
    pub fn with_alpn(mut self, alpn: Vec<String>) -> Result<Self, TlsError> {
        validate_alpn(&alpn)?;
        self.alpn = alpn;
        Ok(self)
    }

    /// `with_verify_time` fixes the verification clock to `unix_secs` for deterministic tests.
    pub fn with_verify_time(mut self, unix_secs: u64) -> Self {
        self.verify_time_unix = Some(unix_secs);
        self
    }

    /// `validate` checks every mutable configuration field before opening a TLS session.
    ///
    /// # Errors
    ///
    /// An invalid ALPN list gives [`TlsError::InvalidAlpn`]. A TOFU target whose server name
    /// differs from `server_name` gives [`TlsError::InvalidServerName`].
    pub fn validate(&self) -> Result<(), TlsError> {
        validate_alpn(&self.alpn)?;
        if let TrustPolicy::Tofu { target, .. } = &self.trust {
            if target.server != self.server_name {
                return Err(TlsError::InvalidServerName);
            }
        }
        Ok(())
    }
}

/// `validate_alpn` checks an RFC 7301 ALPN list for count, length and visible ASCII bytes.
///
/// # Errors
///
/// Any entry outside 1 to 255 visible ASCII bytes, or more than 8 entries, gives
/// [`TlsError::InvalidAlpn`].
pub fn validate_alpn(alpn: &[String]) -> Result<(), TlsError> {
    if alpn.len() > MAX_ALPN_ENTRIES {
        return Err(TlsError::InvalidAlpn);
    }
    for protocol in alpn {
        let bytes = protocol.as_bytes();
        if bytes.is_empty() || bytes.len() > MAX_ALPN_LEN || !bytes.iter().all(u8::is_ascii_graphic)
        {
            return Err(TlsError::InvalidAlpn);
        }
    }
    Ok(())
}
