//! This module connects plaintext TCP and verified `ofw-tls` Electrum endpoints.

use std::io;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use ofw_tls::{
    CertPin, PinKind, PinStore, PinTarget, ServerName, TlsConfig, TofuOutcome, TrustPolicy,
};

use crate::deadline_tcp::{remaining_until, DeadlineTcp};
use crate::stream::ElectrumStream;
use crate::wire::StreamTimeout;
use crate::{ElectrumClient, ElectrumError, ElectrumLimits, ElectrumTimeouts};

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
/// abort before any Electrum JSON-RPC traffic leaves the client. Handshake deadlines clear before
/// the connected stream returns.
pub fn connect_transport(
    endpoint: &ElectrumEndpoint,
    transport: ElectrumTransport<'_>,
    timeouts: ElectrumTimeouts,
) -> Result<ElectrumStream, ElectrumError> {
    if endpoint.port == 0 {
        return Err(ElectrumError::Protocol);
    }
    let deadline = Instant::now()
        .checked_add(timeouts.connect)
        .ok_or(ElectrumError::Protocol)?;
    let tcp = DeadlineTcp::new(open_tcp(endpoint.addr, timeouts.connect)?);
    match transport {
        ElectrumTransport::PlainTcp => {
            remaining_until(deadline).ok_or(ElectrumError::TimedOut)?;
            Ok(ElectrumStream::Plain(tcp))
        }
        ElectrumTransport::Tls {
            policy,
            verify_time_unix,
        } => connect_tls_stream(tcp, deadline, endpoint, policy, verify_time_unix),
    }
}

/// Completes the `ofw-tls` handshake within `connect_deadline` and clears handshake deadlines.
fn connect_tls_stream(
    mut deadline_tcp: DeadlineTcp,
    connect_deadline: Instant,
    endpoint: &ElectrumEndpoint,
    policy: ElectrumTlsPolicy<'_>,
    verify_time_unix: Option<u64>,
) -> Result<ElectrumStream, ElectrumError> {
    let remaining = remaining_until(connect_deadline).ok_or(ElectrumError::TimedOut)?;
    set_tcp_timeouts(&mut deadline_tcp, Some(remaining))?;
    let config = build_tls_config(endpoint, policy, verify_time_unix);
    let mut tls = ofw_tls::connect(deadline_tcp, config)?;
    if !matches!(tls.tofu_outcome(), TofuOutcome::PinnedFirstUse(_))
        && remaining_until(connect_deadline).is_none()
    {
        return Err(ElectrumError::TimedOut);
    }
    set_tcp_timeouts(tls.get_mut(), None)?;
    Ok(ElectrumStream::Tls(tls))
}

/// This sets both read and write deadlines on a `DeadlineTcp` transport.
fn set_tcp_timeouts(tcp: &mut DeadlineTcp, timeout: Option<Duration>) -> Result<(), ElectrumError> {
    tcp.set_read_timeout(timeout)
        .map_err(ElectrumError::from_io)?;
    tcp.set_write_timeout(timeout)
        .map_err(ElectrumError::from_io)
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

    /// `shutdown` sends TLS `close_notify` or shuts down TCP, drops the stream and closes state.
    pub fn shutdown(&mut self) -> io::Result<()> {
        let timeout = self.request_timeout;
        let res = match self.wire.take_stream() {
            Some(mut stream) => {
                let outcome = stream.shutdown_with_timeout(timeout);
                drop(stream);
                outcome
            }
            None => Ok(()),
        };
        self.poison();
        res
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
