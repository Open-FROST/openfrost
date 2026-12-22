use crate::{NetworkKind, WalletSnapshot};
use ofw_wallet::WalletNetwork;
use std::collections::BTreeMap;
mod export;
pub(crate) use export::labels;
#[cfg(test)]
mod tests;

/// Read-only demo configuration, separate from live sync status.
#[derive(Clone, PartialEq, Eq)]
pub struct Settings {
    /// First height to scan.
    pub birthday: u64,
    /// Endpoint and access method, without credentials.
    pub backend: Backend,
    /// Each numbered alternative requires every listed factor.
    pub slots: BTreeMap<u16, Vec<Factor>>,
}

/// Inputs to the demo connection form.
#[derive(Clone, PartialEq, Eq)]
pub struct Backend {
    /// Literal IP address or DNS name.
    pub host: String,
    /// TCP port.
    pub port: u16,
    /// Service and access method.
    pub connection: Connection,
}

/// Protocol choices never contain cookie contents, passwords or secret keys.
#[derive(Clone, PartialEq, Eq)]
pub enum Connection {
    /// Bitcoin Core RPC.
    Core {
        /// Select the cookie instead of an RPC user.
        cookie: bool,
    },
    /// Electrum server.
    Electrum {
        /// Whether transport encryption is enabled.
        tls: bool,
        /// Certificate information for this endpoint.
        pin: Option<Pin>,
    },
}
/// A simulated TLS pin.
#[derive(Clone, PartialEq, Eq)]
pub struct Pin {
    /// SHA-256 fingerprint.
    pub fingerprint: [u8; 32],
    /// Date the certificate was pinned.
    pub date: String,
}
/// A way to unlock local wallet data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Factor {
    /// Password.
    Password,
    /// USB FIDO2 security key.
    SecurityKey,
    /// Touch ID on macOS.
    TouchId,
    /// OS keychain.
    Keychain,
}

const SIGNET_RPC_PORT: u16 = 38_332;
const EXAMPLE_TLS_PORT: u16 = 50_002;
pub(crate) fn sample() -> Settings {
    use Factor::*;
    Settings {
        birthday: 0,
        backend: Backend {
            host: "127.0.0.1".into(),
            port: SIGNET_RPC_PORT,
            connection: Connection::Core { cookie: true },
        },
        slots: BTreeMap::from([
            (1, vec![Keychain]),
            (2, vec![TouchId]),
            (3, vec![Password, SecurityKey]),
        ]),
    }
}

pub(crate) fn electrum() -> Backend {
    Backend {
        host: "electrum.example".into(),
        port: EXAMPLE_TLS_PORT,
        connection: Connection::Electrum {
            tls: true,
            pin: Some(Pin {
                fingerprint: std::array::from_fn(|i| i as u8),
                date: "14 Nov 2026".into(),
            }),
        },
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct Info {
    pub name: String,
    pub network: NetworkKind,
    pub threshold: (u16, u16),
    pub settings: Settings,
}
impl Info {
    pub fn new(w: &WalletSnapshot) -> Self {
        Self {
            name: w.name.clone(),
            network: w.network,
            threshold: w.threshold,
            settings: w.settings.clone(),
        }
    }
    pub fn net(&self) -> WalletNetwork {
        match self.network {
            NetworkKind::Mainnet => WalletNetwork::Main,
            NetworkKind::Signet => WalletNetwork::Signet,
            NetworkKind::Regtest => WalletNetwork::Regtest,
            NetworkKind::Testnet4 => WalletNetwork::Testnet4,
        }
    }
}

pub(crate) const HOST_LEN: usize = 253;
pub(crate) const PORT_LEN: usize = 5;
pub(crate) fn valid_host(text: &str) -> bool {
    const LABEL: usize = 63;
    if text.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    text.len() <= HOST_LEN
        && text.bytes().any(|c| c.is_ascii_alphabetic())
        && text.split('.').all(|s| {
            (1..=LABEL).contains(&s.len())
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
pub(crate) fn valid_port(text: &str) -> bool {
    text.len() <= PORT_LEN
        && text.bytes().all(|b| b.is_ascii_digit())
        && text.parse::<u16>().is_ok_and(|v| v != 0)
}

// Reject a whole oversize paste. The field holds one more than the limit.
pub(crate) const MAX_INPUT: usize = 16_384;
pub(crate) const MAX_LINES: usize = 128;

pub(crate) struct Preview {
    pub labels: usize,
    pub refusals: Vec<String>,
}
pub(crate) fn preview(input: &str, network: WalletNetwork) -> Result<Preview, &'static str> {
    use ofw_wallet::{LabelStore, WalletError};
    if input.chars().count() > MAX_INPUT || input.lines().count() > MAX_LINES {
        return Err("Paste a smaller batch.");
    }
    if input.trim().is_empty() {
        return Err("Paste BIP-329 records first.");
    }
    let mut store = LabelStore::new(network);
    let mut refusals = Vec::new();
    for (index, line) in input
        .lines()
        .enumerate()
        .filter(|(_, s)| !s.trim().is_empty())
    {
        let why = match store.import_jsonl(line) {
            Ok(0) => "unknown type",
            Ok(_) => continue,
            Err(WalletError::PrivateKeyRefused) => "private key refused",
            Err(WalletError::WrongNetwork) => "wrong network",
            Err(WalletError::InvalidAddress) => "invalid address",
            Err(_) => "invalid record",
        };
        refusals.push(format!("Line {}: {why}", index + 1));
    }
    let labels = store.records().filter(|r| r.label.is_some()).count();
    Ok(Preview { labels, refusals })
}
