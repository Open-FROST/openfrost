use crate::Error::{self, InvalidUrl};
use ofw_nostr::Text;
use ofw_tls::{CertPin, ServerName, TrustPolicy};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

/// The URL length limit includes the scheme, authority, path and query.
pub const MAX_URL_BYTES: usize = 2048;
const DEFAULT_PORT: u16 = 443;

/// A validated public WSS URL. The driver never logs its path or query.
/// Clones share the request target. Its storage is wiped on final drop.
///
/// ```compile_fail
/// fn log(url: &ofw_nostr_net::RelayUrl) {
///     eprintln!("{url:?}");
/// }
/// ```
#[derive(Clone)]
pub struct RelayUrl {
    name: ServerName,
    port: u16,
    host: String,
    path: Arc<Text>,
}

impl RelayUrl {
    /// Parse a WSS URL with an ASCII DNS name, IPv4 address or bracketed IPv6 address.
    /// Keep secrets out of the URL. The HTTP upgrade copies the path and
    /// query into an ordinary request buffer.
    pub fn parse(raw: &str) -> Result<Self, Error> {
        if raw.len() > MAX_URL_BYTES {
            return Err(InvalidUrl);
        }
        let rest = raw.strip_prefix("wss://").ok_or(InvalidUrl)?;
        let (authority, target) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let (name, explicit) = authority_parts(authority)?;
        let mut host = match name.ip() {
            Some(IpAddr::V6(ip)) => format!("[{ip}]"),
            _ => name.verify_name(),
        };
        if let Some(port) = explicit {
            host.push(':');
            host.push_str(&port.to_string());
        }
        Ok(Self {
            name,
            host,
            port: explicit.unwrap_or(DEFAULT_PORT),
            path: Arc::new(request_path(target)?),
        })
    }

    /// Return the TLS identity for address resolution.
    pub fn server_name(&self) -> &ServerName {
        &self.name
    }

    /// Return the HTTP Host field, including an explicit port.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Return the path and optional query for the upgrade.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Return the TCP port, which defaults to 443.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Associate a resolved address with the original host. IP literals must match.
    /// TLS uses the system roots by default.
    pub fn resolve(self, ip: IpAddr) -> Result<Endpoint, Error> {
        if self.name.ip().is_some_and(|literal| literal != ip) {
            return Err(InvalidUrl);
        }
        Ok(Endpoint {
            addr: SocketAddr::new(ip, self.port),
            url: self,
            trust: Trust::System,
        })
    }
}

fn authority_parts(authority: &str) -> Result<(ServerName, Option<u16>), Error> {
    let end = if authority.starts_with('[') {
        authority.find(']').ok_or(InvalidUrl)? + 1
    } else {
        authority.find(':').unwrap_or(authority.len())
    };
    let (raw, suffix) = authority.split_at(end);
    let name = ServerName::parse(raw).map_err(|_| InvalidUrl)?;
    if suffix.is_empty() {
        return Ok((name, None));
    }
    let digits = suffix.strip_prefix(':').ok_or(InvalidUrl)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InvalidUrl);
    }
    let port = digits
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or(InvalidUrl)?;
    Ok((name, Some(port)))
}

fn request_path(target: &str) -> Result<Text, Error> {
    let mut bytes = target.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            for _ in 0..2 {
                if !bytes.next().is_some_and(|c| c.is_ascii_hexdigit()) {
                    return Err(InvalidUrl);
                }
            }
        } else if !b.is_ascii_alphanumeric() && !b"-._~!$&'()*+,;=:@/?".contains(&b) {
            return Err(InvalidUrl);
        }
    }
    if target.starts_with('/') {
        Ok(target.into())
    } else {
        Ok(format!("/{target}").into())
    }
}

#[derive(Clone)]
enum Trust {
    System,
    Roots(Vec<Vec<u8>>),
    Pin(CertPin),
}

/// A resolved relay with a fixed TLS identity and verification policy.
#[derive(Clone)]
pub struct Endpoint {
    pub(crate) url: RelayUrl,
    pub(crate) addr: SocketAddr,
    trust: Trust,
}

impl Endpoint {
    /// Check the certificate and host against only these DER roots.
    pub fn with_roots(mut self, roots: Vec<Vec<u8>>) -> Self {
        self.trust = Trust::Roots(roots);
        self
    }

    /// Require this certificate or public key pin and a valid certificate time window.
    pub fn with_pin(mut self, pin: CertPin) -> Self {
        self.trust = Trust::Pin(pin);
        self
    }

    pub(crate) fn policy(&self) -> TrustPolicy<'_> {
        match &self.trust {
            Trust::System => TrustPolicy::SystemRoots,
            Trust::Roots(roots) => TrustPolicy::CustomRoots(roots),
            Trust::Pin(pin) => TrustPolicy::Pinned(*pin),
        }
    }
}
