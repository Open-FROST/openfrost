//! This module defines [`WalletNetwork`] and lossless conversions across Bitcoin crates.

use std::fmt;
use std::str::FromStr;

use bitcoin::{Network, NetworkKind};
use ofw_core_rpc::ChainNetwork;

use crate::WalletError;

/// This names the lifetime Bitcoin network of a watch-only wallet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WalletNetwork {
    /// This is Bitcoin mainnet.
    Main,
    /// This is Bitcoin testnet3.
    Testnet3,
    /// This is Bitcoin testnet4.
    Testnet4,
    /// This is Bitcoin signet.
    Signet,
    /// This is a local regtest chain.
    Regtest,
}

impl WalletNetwork {
    /// `to_bitcoin_network` maps this network to `bitcoin::Network`.
    pub const fn to_bitcoin_network(self) -> Network {
        match self {
            Self::Main => Network::Bitcoin,
            Self::Testnet3 => Network::Testnet,
            Self::Testnet4 => Network::Testnet4,
            Self::Signet => Network::Signet,
            Self::Regtest => Network::Regtest,
        }
    }

    /// `from_bitcoin_network` maps `bitcoin::Network` to [`WalletNetwork`].
    pub const fn from_bitcoin_network(network: Network) -> Self {
        match network {
            Network::Bitcoin => Self::Main,
            Network::Testnet => Self::Testnet3,
            Network::Testnet4 => Self::Testnet4,
            Network::Signet => Self::Signet,
            Network::Regtest => Self::Regtest,
        }
    }

    /// `to_network_kind` maps this network to `bitcoin::NetworkKind` for BIP-32 keys.
    pub const fn to_network_kind(self) -> NetworkKind {
        match self {
            Self::Main => NetworkKind::Main,
            Self::Testnet3 | Self::Testnet4 | Self::Signet | Self::Regtest => NetworkKind::Test,
        }
    }

    /// `to_core_network` maps this network to `ofw_core_rpc::ChainNetwork`.
    pub const fn to_core_network(self) -> ChainNetwork {
        match self {
            Self::Main => ChainNetwork::Main,
            Self::Testnet3 => ChainNetwork::Testnet3,
            Self::Testnet4 => ChainNetwork::Testnet4,
            Self::Signet => ChainNetwork::Signet,
            Self::Regtest => ChainNetwork::Regtest,
        }
    }

    /// `from_core_network` maps `ofw_core_rpc::ChainNetwork` to [`WalletNetwork`].
    pub const fn from_core_network(network: ChainNetwork) -> Self {
        match network {
            ChainNetwork::Main => Self::Main,
            ChainNetwork::Testnet3 => Self::Testnet3,
            ChainNetwork::Testnet4 => Self::Testnet4,
            ChainNetwork::Signet => Self::Signet,
            ChainNetwork::Regtest => Self::Regtest,
        }
    }

    /// `as_str` returns the canonical lowercase network identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Testnet3 => "testnet3",
            Self::Testnet4 => "testnet4",
            Self::Signet => "signet",
            Self::Regtest => "regtest",
        }
    }

    /// `parse_name` parses a canonical or Bitcoin Core network name.
    ///
    /// # Errors
    ///
    /// Unknown names return [`WalletError::InvalidNetwork`].
    pub fn parse_name(text: &str) -> Result<Self, WalletError> {
        match text {
            "main" | "bitcoin" => Ok(Self::Main),
            "testnet3" | "test" | "testnet" => Ok(Self::Testnet3),
            "testnet4" => Ok(Self::Testnet4),
            "signet" => Ok(Self::Signet),
            "regtest" => Ok(Self::Regtest),
            _ => Err(WalletError::InvalidNetwork),
        }
    }

    /// `bech32_hrp` returns the lowercase SegWit human-readable prefix for this network.
    pub const fn bech32_hrp(self) -> &'static str {
        match self {
            Self::Main => "bc",
            Self::Testnet3 | Self::Testnet4 | Self::Signet => "tb",
            Self::Regtest => "bcrt",
        }
    }

    /// `is_mainnet` reports whether this network is Bitcoin mainnet.
    pub const fn is_mainnet(self) -> bool {
        matches!(self, Self::Main)
    }
}

impl fmt::Display for WalletNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WalletNetwork {
    type Err = WalletError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse_name(text)
    }
}

impl From<WalletNetwork> for Network {
    fn from(network: WalletNetwork) -> Self {
        network.to_bitcoin_network()
    }
}

impl From<Network> for WalletNetwork {
    fn from(network: Network) -> Self {
        Self::from_bitcoin_network(network)
    }
}

impl From<WalletNetwork> for NetworkKind {
    fn from(network: WalletNetwork) -> Self {
        network.to_network_kind()
    }
}

impl From<WalletNetwork> for ChainNetwork {
    fn from(network: WalletNetwork) -> Self {
        network.to_core_network()
    }
}

impl From<ChainNetwork> for WalletNetwork {
    fn from(network: ChainNetwork) -> Self {
        Self::from_core_network(network)
    }
}
