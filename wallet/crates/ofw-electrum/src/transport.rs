//! This module provides plaintext TCP and `ofw-tls` transports for Electrum connections.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use ofw_tls::{
    CertPin, PeerCert, PinKind, PinStore, PinTarget, ServerName, TlsConfig, TlsStream, TofuOutcome,
    TrustPolicy,
};

use crate::deadline_tcp::DeadlineTcp;
use crate::wire::StreamTimeout;
use crate::{ElectrumClient, ElectrumError, ElectrumLimits, ElectrumTimeouts};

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
        match self {
            Self::Plain(tcp) => tcp.get_ref().shutdown(Shutdown::Both),
            Self::Tls(tls) => tls.shutdown(),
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

/// `ElectrumEndpoint` identifies a remote Electrum server socket, TLS identity and pin port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectrumEndpoint {
    /// This is the resolved socket address for TCP connection setup.
    pub addr: SocketAddr,
    /// This is the validated peer DNS name or IP literal for TLS SNI and TOFU pinning.
    pub server_name: ServerName,
    /// This is the TCP port recorded in TOFU pin targets.
    pub port: u16,
}

impl ElectrumEndpoint {
    /// `new` builds an endpoint from `addr` and a validated `server_name`.
    pub fn new(addr: SocketAddr, server_name: ServerName) -> Self {
        Self {
            addr,
            server_name,
            port: addr.port(),
        }
    }

    /// `from_addr` builds an endpoint whose TLS identity is the IP literal of `addr`.
    pub fn from_addr(addr: SocketAddr) -> Self {
        Self::new(addr, ServerName::from_ip(addr.ip()))
    }
}

/// `ElectrumTlsPolicy` chooses how an Electrum TLS connection verifies the peer certificate.
pub enum ElectrumTlsPolicy<'a> {
    /// Pin the peer certificate on first completed handshake and require a match afterward.
    Tofu {
        /// This chooses leaf or SPKI SHA-256 pinning on first use.
        kind: PinKind,
        /// This stores and looks up recorded pins.
        store: &'a mut dyn PinStore,
    },
    /// Require an exact certificate pin match.
    Pinned(CertPin),
    /// Verify the certificate chain against the operating system root store.
    SystemRoots,
    /// Verify the certificate chain against only these DER root certificates.
    CustomRoots(&'a [Vec<u8>]),
}

/// `ElectrumTransport` selects plaintext TCP or `ofw-tls` with a verification policy.
pub enum ElectrumTransport<'a> {
    /// Connect over plaintext TCP without TLS encryption.
    PlainTcp,
    /// Connect over `ofw-tls` using `policy` and an optional verification clock.
    Tls {
        /// This selects TOFU, exact pinning, OS roots or custom roots.
        policy: ElectrumTlsPolicy<'a>,
        /// This overrides the system Unix clock for deterministic certificate tests.
        verify_time_unix: Option<u64>,
    },
}

/// `connect_transport` opens a TCP or verified `ofw-tls` stream to `endpoint`.
///
/// TLS handshake and TOFU pin verification finish before this function returns, so pin mismatches
/// abort before any Electrum JSON-RPC traffic leaves the client.
pub fn connect_transport(
    endpoint: &ElectrumEndpoint,
    transport: ElectrumTransport<'_>,
    timeouts: ElectrumTimeouts,
) -> Result<ElectrumStream, ElectrumError> {
    if endpoint.port == 0 {
        return Err(ElectrumError::Protocol);
    }
    let connect_deadline = Instant::now()
        .checked_add(timeouts.connect)
        .ok_or(ElectrumError::Protocol)?;
    let tcp = open_tcp(endpoint.addr, timeouts.connect)?;
    let deadline_tcp = DeadlineTcp::new(tcp);
    match transport {
        ElectrumTransport::PlainTcp => Ok(ElectrumStream::Plain(deadline_tcp)),
        ElectrumTransport::Tls {
            policy,
            verify_time_unix,
        } => connect_tls_stream(
            deadline_tcp,
            connect_deadline,
            endpoint,
            policy,
            verify_time_unix,
        ),
    }
}

/// Completes the `ofw-tls` handshake within `connect_deadline`.
fn connect_tls_stream(
    mut deadline_tcp: DeadlineTcp,
    connect_deadline: Instant,
    endpoint: &ElectrumEndpoint,
    policy: ElectrumTlsPolicy<'_>,
    verify_time_unix: Option<u64>,
) -> Result<ElectrumStream, ElectrumError> {
    let remaining = connect_deadline
        .checked_duration_since(Instant::now())
        .filter(|dur| !dur.is_zero())
        .ok_or(ElectrumError::TimedOut)?;
    deadline_tcp
        .set_read_timeout(Some(remaining))
        .map_err(ElectrumError::from_io)?;
    deadline_tcp
        .set_write_timeout(Some(remaining))
        .map_err(ElectrumError::from_io)?;
    let config = build_tls_config(endpoint, policy, verify_time_unix);
    let tls = ofw_tls::connect(deadline_tcp, config)?;
    Ok(ElectrumStream::Tls(tls))
}

impl ElectrumClient<ElectrumStream> {
    /// `connect` opens `transport` to `endpoint` and negotiates Electrum protocol v1.4.
    pub fn connect(
        endpoint: &ElectrumEndpoint,
        transport: ElectrumTransport<'_>,
        timeouts: ElectrumTimeouts,
        limits: ElectrumLimits,
    ) -> Result<Self, ElectrumError> {
        let stream = connect_transport(endpoint, transport, timeouts)?;
        Self::from_stream(stream, timeouts.request, limits)
    }

    /// `connect_plain` opens a plaintext TCP session to `addr` and negotiates Electrum v1.4.
    pub fn connect_plain(
        addr: SocketAddr,
        timeouts: ElectrumTimeouts,
        limits: ElectrumLimits,
    ) -> Result<Self, ElectrumError> {
        let endpoint = ElectrumEndpoint::from_addr(addr);
        Self::connect(&endpoint, ElectrumTransport::PlainTcp, timeouts, limits)
    }

    /// `connect_tls` opens a verified `ofw-tls` session to `endpoint` and negotiates v1.4.
    pub fn connect_tls(
        endpoint: &ElectrumEndpoint,
        policy: ElectrumTlsPolicy<'_>,
        timeouts: ElectrumTimeouts,
        limits: ElectrumLimits,
    ) -> Result<Self, ElectrumError> {
        let transport = ElectrumTransport::Tls {
            policy,
            verify_time_unix: None,
        };
        Self::connect(endpoint, transport, timeouts, limits)
    }

    /// `shutdown` marks the client closed and sends TLS `close_notify` or shuts down TCP.
    pub fn shutdown(&mut self) -> io::Result<()> {
        self.poison();
        self.wire_mut().get_mut().shutdown()
    }
}

/// Connects a TCP socket with `connect_timeout` and enables `TCP_NODELAY`.
fn open_tcp(addr: SocketAddr, connect_timeout: Duration) -> Result<TcpStream, ElectrumError> {
    if connect_timeout.is_zero() {
        return Err(ElectrumError::TimedOut);
    }
    let tcp = TcpStream::connect_timeout(&addr, connect_timeout).map_err(ElectrumError::from_io)?;
    tcp.set_nodelay(true).map_err(ElectrumError::from_io)?;
    Ok(tcp)
}

/// Translates `ElectrumTlsPolicy` and `endpoint` into an `ofw-tls` configuration.
fn build_tls_config<'a>(
    endpoint: &ElectrumEndpoint,
    policy: ElectrumTlsPolicy<'a>,
    verify_time_unix: Option<u64>,
) -> TlsConfig<'a> {
    let trust = match policy {
        ElectrumTlsPolicy::Tofu { kind, store } => TrustPolicy::Tofu {
            target: PinTarget::new(endpoint.server_name.clone(), endpoint.port),
            kind,
            store,
        },
        ElectrumTlsPolicy::Pinned(pin) => TrustPolicy::Pinned(pin),
        ElectrumTlsPolicy::SystemRoots => TrustPolicy::SystemRoots,
        ElectrumTlsPolicy::CustomRoots(roots) => TrustPolicy::CustomRoots(roots),
    };
    let mut config = TlsConfig::new(endpoint.server_name.clone(), trust);
    if let Some(unix_secs) = verify_time_unix {
        config = config.with_verify_time(unix_secs);
    }
    config
}
