//! This module validates and canonicalizes TLS server names.

#![forbid(unsafe_code)]

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use crate::TlsError;

/// DNS names have at most 253 ASCII bytes without a trailing dot.
const MAX_DNS_NAME_LEN: usize = 253;

/// Each DNS label has at most 63 ASCII bytes.
const MAX_DNS_LABEL_LEN: usize = 63;

/// This holds the validated form of a [`ServerName`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum HostKind {
    /// Canonical lowercase ASCII DNS hostname without a trailing dot.
    Dns(String),
    /// Bare IPv4 or IPv6 literal address.
    Ip(IpAddr),
}

/// `ServerName` is a validated TLS peer identity, either a canonical DNS name or an IP address.
///
/// DNS names are stored in lowercase ASCII so comparisons and pin lookups are case-insensitive.
/// IP literals omit SNI per RFC 6066 section 3 while keeping their canonical address for
/// certificate verification.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerName(HostKind);

impl ServerName {
    /// `parse` validates a DNS hostname or an IPv4 or IPv6 literal.
    ///
    /// Bracketed IPv6 literals such as `[::1]` normalize to bare addresses. Host-and-port forms,
    /// trailing dots, malformed numeric addresses and non-ASCII bytes fail validation.
    ///
    /// # Errors
    ///
    /// Any empty, malformed or ambiguous server name gives [`TlsError::InvalidServerName`].
    pub fn parse(raw: &str) -> Result<Self, TlsError> {
        if raw.is_empty() {
            return Err(TlsError::InvalidServerName);
        }
        if raw.starts_with('[') || raw.ends_with(']') {
            return parse_bracketed_ipv6(raw);
        }
        if raw.contains(':') {
            return Ipv6Addr::from_str(raw)
                .map(|ip| Self::from_ip(IpAddr::V6(ip)))
                .map_err(|_| TlsError::InvalidServerName);
        }
        if let Ok(ip) = Ipv4Addr::from_str(raw) {
            return Ok(Self::from_ip(IpAddr::V4(ip)));
        }
        parse_dns_name(raw)
    }

    /// `from_ip` builds a server name from a parsed IP address.
    pub fn from_ip(ip: IpAddr) -> Self {
        Self(HostKind::Ip(ip))
    }

    /// `is_ip` reports whether this server name holds an IP literal.
    pub fn is_ip(&self) -> bool {
        matches!(self.0, HostKind::Ip(_))
    }

    /// `ip` gives the IP address when this server name is an IP literal.
    pub fn ip(&self) -> Option<IpAddr> {
        match self.0 {
            HostKind::Ip(ip) => Some(ip),
            HostKind::Dns(_) => None,
        }
    }

    /// `dns` gives the canonical lowercase hostname when this server name is a DNS name.
    pub fn dns(&self) -> Option<&str> {
        match &self.0 {
            HostKind::Dns(name) => Some(name.as_str()),
            HostKind::Ip(_) => None,
        }
    }

    /// `sni_hostname` gives the DNS hostname to send in TLS SNI, or `None` for IP literals.
    ///
    /// RFC 6066 section 3 forbids literal IPv4 and IPv6 addresses inside the TLS SNI extension.
    pub fn sni_hostname(&self) -> Option<&str> {
        self.dns()
    }

    /// `verify_name` gives the canonical DNS name or bare IP text for certificate matching.
    pub fn verify_name(&self) -> String {
        match &self.0 {
            HostKind::Dns(name) => name.clone(),
            HostKind::Ip(ip) => ip.to_string(),
        }
    }
}

impl From<IpAddr> for ServerName {
    fn from(ip: IpAddr) -> Self {
        Self::from_ip(ip)
    }
}

impl FromStr for ServerName {
    type Err = TlsError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse(raw)
    }
}

impl fmt::Display for ServerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            HostKind::Dns(name) => f.write_str(name),
            HostKind::Ip(ip) => write!(f, "{ip}"),
        }
    }
}

/// Parses a bracketed IPv6 literal like `[::1]` and rejects bracketed IPv4 or port suffixes.
fn parse_bracketed_ipv6(raw: &str) -> Result<ServerName, TlsError> {
    let inner = raw
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .ok_or(TlsError::InvalidServerName)?;
    Ipv6Addr::from_str(inner)
        .map(|ip| ServerName::from_ip(IpAddr::V6(ip)))
        .map_err(|_| TlsError::InvalidServerName)
}

/// Validates an ASCII LDH DNS name without a trailing dot and rejects numeric final labels.
fn parse_dns_name(raw: &str) -> Result<ServerName, TlsError> {
    if raw.len() > MAX_DNS_NAME_LEN || raw.starts_with('.') || raw.ends_with('.') {
        return Err(TlsError::InvalidServerName);
    }
    let mut last_label = "";
    for label in raw.split('.') {
        if !is_valid_label(label) {
            return Err(TlsError::InvalidServerName);
        }
        last_label = label;
    }
    if is_numeric_tld(last_label) {
        return Err(TlsError::InvalidServerName);
    }
    Ok(ServerName(HostKind::Dns(raw.to_ascii_lowercase())))
}

/// Reports whether `label` is a valid non-empty LDH DNS label.
fn is_valid_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_DNS_LABEL_LEN {
        return false;
    }
    if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    bytes
        .iter()
        .all(|&byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Reports whether a final DNS label looks like a decimal or hex number.
fn is_numeric_tld(label: &str) -> bool {
    if label.bytes().all(|byte| byte.is_ascii_digit()) {
        return true;
    }
    let hex = label
        .strip_prefix("0x")
        .or_else(|| label.strip_prefix("0X"));
    matches!(hex, Some(digits) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit()))
}
