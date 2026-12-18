//! This module represents watch-only Taproot and SegWit output descriptors.

mod format;
mod parse;
mod secret;

pub(crate) use parse::{has_master_key_fields, refuse_descriptor_secret};
pub(crate) use secret::contains_secret_key_material;

use std::fmt;

use bitcoin::bip32::{ChildNumber, Xpub};
use bitcoin::key::{CompressedPublicKey, XOnlyPublicKey};
use bitcoin::secp256k1::{Secp256k1, VerifyOnly};

use crate::checksum::attach_descriptor_checksum;
use crate::{WalletError, WalletNetwork};

/// This identifies the external receive chain or internal change chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeychainKind {
    /// Receive addresses handed to payers.
    External,
    /// Change addresses created by wallet spends.
    Internal,
}

/// This identifies the output script template of a watch-only descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptKind {
    /// BIP-341 and BIP-86 key-path-only Taproot (`tr(...)`).
    Tr,
    /// BIP-84 native SegWit v0 pay-to-witness-public-key-hash (`wpkh(...)`).
    Wpkh,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct KeyOrigin {
    pub(super) fingerprint: [u8; 4],
    pub(super) path: Vec<ChildNumber>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StaticKey {
    XOnly(XOnlyPublicKey),
    Compressed(CompressedPublicKey),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BranchKey {
    Ranged(Xpub),
    Static(StaticKey),
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum KeySpec {
    Ranged {
        xpub: Xpub,
        prefix: Vec<ChildNumber>,
        external_branch: Option<ChildNumber>,
        internal_branch: Option<ChildNumber>,
    },
    Static(StaticKey),
}

impl KeySpec {
    pub(super) fn ranged(
        xpub: Xpub,
        prefix: Vec<ChildNumber>,
        external_branch: Option<ChildNumber>,
        internal_branch: Option<ChildNumber>,
    ) -> Self {
        Self::Ranged {
            xpub,
            prefix,
            external_branch,
            internal_branch,
        }
    }
}

/// This holds a validated watch-only output descriptor bound to one Bitcoin network.
///
/// Its [`fmt::Debug`] prints `WalletDescriptor(..)` so keys and paths never enter logs.
#[derive(Clone, PartialEq, Eq)]
pub struct WalletDescriptor {
    network: WalletNetwork,
    script_kind: ScriptKind,
    origin: Option<KeyOrigin>,
    key: KeySpec,
}

impl fmt::Debug for WalletDescriptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WalletDescriptor(..)")
    }
}

impl WalletDescriptor {
    pub(super) fn from_parts(
        network: WalletNetwork,
        script_kind: ScriptKind,
        origin: Option<KeyOrigin>,
        key: KeySpec,
    ) -> Self {
        Self {
            network,
            script_kind,
            origin,
            key,
        }
    }

    pub(super) fn origin_ref(&self) -> Option<&KeyOrigin> {
        self.origin.as_ref()
    }

    pub(super) fn key_ref(&self) -> &KeySpec {
        &self.key
    }

    /// `parse` validates a watch-only `tr(...)` or `wpkh(...)` descriptor for `expected_net`.
    pub fn parse(text: &str, expected_net: WalletNetwork) -> Result<Self, WalletError> {
        parse::parse_descriptor(text, expected_net)
    }

    /// `from_pair` joins matching external and internal ranged descriptors into one multipath
    /// descriptor for `expected_net`.
    ///
    /// Both inputs pass the length cap and the secret scan before the parser reads either input.
    /// A syntax error in one input thus can't hide a private key in the other input.
    pub fn from_pair(
        external: &str,
        internal: &str,
        expected_net: WalletNetwork,
    ) -> Result<Self, WalletError> {
        parse::screen_input(external)?;
        parse::screen_input(internal)?;
        let ext = Self::parse(external, expected_net)?;
        let int = Self::parse(internal, expected_net)?;
        if ext.script_kind != int.script_kind || ext.origin != int.origin {
            return Err(WalletError::InvalidDescriptor);
        }
        let (xpub, prefix, ext_b, int_b) = extract_pair_branches(ext.key, int.key)?;
        Ok(Self::from_parts(
            expected_net,
            ext.script_kind,
            ext.origin,
            KeySpec::ranged(xpub, prefix, Some(ext_b), Some(int_b)),
        ))
    }

    /// `network` returns the wallet's lifetime Bitcoin network.
    pub const fn network(&self) -> WalletNetwork {
        self.network
    }

    /// `script_kind` returns whether this descriptor builds `tr` or `wpkh` outputs.
    pub const fn script_kind(&self) -> ScriptKind {
        self.script_kind
    }

    /// `is_ranged` reports whether this descriptor derives indexed child addresses.
    pub const fn is_ranged(&self) -> bool {
        matches!(self.key, KeySpec::Ranged { .. })
    }

    /// `has_internal` reports whether this descriptor defines an internal change branch.
    pub const fn has_internal(&self) -> bool {
        matches!(
            self.key,
            KeySpec::Ranged {
                internal_branch: Some(_),
                ..
            }
        )
    }

    /// `to_canonical_string` formats this descriptor with a valid BIP-380 checksum.
    pub fn to_canonical_string(&self) -> String {
        attach_descriptor_checksum(&self.format_body(None))
            .expect("canonical descriptor uses BIP-380 charset")
    }

    /// `abbreviated_origin` returns this wallet's BIP-329 origin, such as
    /// `tr([73c5da0a/86'/0'/0'])`.
    ///
    /// [`crate::LabelStore::label_for`] takes it to pick this wallet's labels. A descriptor without
    /// key origin information returns `None`.
    pub fn abbreviated_origin(&self) -> Option<String> {
        self.format_abbreviated_origin()
    }

    /// `to_keychain_string` formats the single-path descriptor of `keychain` with a valid BIP-380
    /// checksum.
    ///
    /// A multipath `<a;b>` descriptor splits into its external and internal descriptors. A
    /// descriptor without an internal branch returns `None` for [`KeychainKind::Internal`].
    pub fn to_keychain_string(&self, keychain: KeychainKind) -> Option<String> {
        if keychain == KeychainKind::Internal && !self.has_internal() {
            return None;
        }
        let body = self.format_body(Some(keychain));
        Some(attach_descriptor_checksum(&body).expect("keychain descriptor uses BIP-380 charset"))
    }

    /// Derives the branch-level key source for `keychain`.
    pub(crate) fn derive_branch_key(
        &self,
        secp: &Secp256k1<VerifyOnly>,
        keychain: KeychainKind,
    ) -> Result<BranchKey, WalletError> {
        match &self.key {
            KeySpec::Static(key) => match keychain {
                KeychainKind::External => Ok(BranchKey::Static(*key)),
                KeychainKind::Internal => Err(WalletError::NoInternalKeychain),
            },
            KeySpec::Ranged {
                xpub,
                prefix,
                external_branch,
                internal_branch,
            } => {
                let mut path = prefix.clone();
                match keychain {
                    KeychainKind::External => path.extend(*external_branch),
                    KeychainKind::Internal => {
                        path.push(internal_branch.ok_or(WalletError::NoInternalKeychain)?);
                    }
                }
                let derived = xpub
                    .derive_pub(secp, &path)
                    .map_err(|_| WalletError::InvalidDescriptor)?;
                Ok(BranchKey::Ranged(derived))
            }
        }
    }
}

fn extract_pair_branches(
    ext: KeySpec,
    int: KeySpec,
) -> Result<(Xpub, Vec<ChildNumber>, ChildNumber, ChildNumber), WalletError> {
    let KeySpec::Ranged {
        xpub: ex,
        prefix: ep,
        external_branch: Some(eb),
        internal_branch: None,
    } = ext
    else {
        return Err(WalletError::InvalidDescriptor);
    };
    let KeySpec::Ranged {
        xpub: ix,
        prefix: ip,
        external_branch: Some(ib),
        internal_branch: None,
    } = int
    else {
        return Err(WalletError::InvalidDescriptor);
    };
    if ex != ix || ep != ip || eb == ib {
        return Err(WalletError::InvalidDescriptor);
    }
    Ok((ex, ep, eb, ib))
}
