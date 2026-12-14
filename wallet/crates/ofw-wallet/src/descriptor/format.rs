//! This module formats watch-only descriptors, builds Core import entries, and derives scripts.

use bitcoin::bip32::ChildNumber;
use bitcoin::key::CompressedPublicKey;
use bitcoin::secp256k1::{Secp256k1, VerifyOnly};
use bitcoin::ScriptBuf;
use ofw_codec::hex;
use ofw_core_rpc::{ImportDescriptor, ImportTimestamp};

use crate::checksum::attach_descriptor_checksum;
use crate::derive::MAX_DERIVED_PER_KEYCHAIN;
use crate::descriptor::{BranchKey, KeySpec, ScriptKind, StaticKey, WalletDescriptor};
use crate::{KeychainKind, WalletError};

impl WalletDescriptor {
    /// Builds Bitcoin Core import entries covering `start..=end` with fresh BIP-380 checksums.
    pub(crate) fn to_core_descriptors_range(&self, start: u32, end: u32) -> Vec<ImportDescriptor> {
        if !self.is_ranged() {
            return vec![ImportDescriptor {
                desc: self.to_canonical_string(),
                active: false,
                internal: None,
                range: None,
                next_index: None,
                timestamp: ImportTimestamp::Now,
                label: None,
            }];
        }
        let mut out = vec![self.core_entry(KeychainKind::External, start, end)];
        if self.has_internal() {
            out.push(self.core_entry(KeychainKind::Internal, start, end));
        }
        out
    }

    /// Formats one Bitcoin Core `ImportDescriptor` entry for a single keychain.
    fn core_entry(&self, keychain: KeychainKind, start: u32, end: u32) -> ImportDescriptor {
        let desc = attach_descriptor_checksum(&self.format_body(Some(keychain)))
            .expect("core descriptor uses BIP-380 charset");
        ImportDescriptor {
            desc,
            active: true,
            internal: Some(keychain == KeychainKind::Internal),
            range: Some((start, end)),
            next_index: None,
            timestamp: ImportTimestamp::Now,
            label: None,
        }
    }

    /// Formats the checksum-free descriptor body, optionally pinned to one keychain branch.
    pub(super) fn format_body(&self, single: Option<KeychainKind>) -> String {
        let func = match self.script_kind() {
            ScriptKind::Tr => "tr",
            ScriptKind::Wpkh => "wpkh",
        };
        let mut out = format!("{func}(");
        if let Some(origin) = self.origin_ref() {
            out.push('[');
            out.push_str(&hex::encode(&origin.fingerprint));
            for step in &origin.path {
                out.push('/');
                push_child(&mut out, *step);
            }
            out.push(']');
        }
        push_key_body(&mut out, self.key_ref(), single);
        out.push(')');
        out
    }
}

impl BranchKey {
    /// Derives one Taproot or P2WPKH locking script at `index`.
    pub(crate) fn derive_script(
        self,
        secp: &Secp256k1<VerifyOnly>,
        kind: ScriptKind,
        index: u32,
    ) -> Result<ScriptBuf, WalletError> {
        match self {
            Self::Static(key) if index == 0 => static_script(secp, kind, key),
            Self::Static(_) => Err(WalletError::DerivationLimitReached),
            Self::Ranged(xpub) => {
                if index >= MAX_DERIVED_PER_KEYCHAIN {
                    return Err(WalletError::DerivationLimitReached);
                }
                let child = ChildNumber::from_normal_idx(index)
                    .map_err(|_| WalletError::DerivationLimitReached)?;
                let leaf = xpub
                    .ckd_pub(secp, child)
                    .map_err(|_| WalletError::InvalidDescriptor)?;
                match kind {
                    ScriptKind::Tr => Ok(ScriptBuf::new_p2tr(secp, leaf.to_x_only_pub(), None)),
                    ScriptKind::Wpkh => Ok(ScriptBuf::new_p2wpkh(
                        &CompressedPublicKey(leaf.public_key).wpubkey_hash(),
                    )),
                }
            }
        }
    }
}

/// Builds the locking script for a non-ranged static public key.
fn static_script(
    secp: &Secp256k1<VerifyOnly>,
    kind: ScriptKind,
    key: StaticKey,
) -> Result<ScriptBuf, WalletError> {
    match (kind, key) {
        (ScriptKind::Tr, StaticKey::XOnly(pk)) => Ok(ScriptBuf::new_p2tr(secp, pk, None)),
        (ScriptKind::Tr, StaticKey::Compressed(pk)) => {
            Ok(ScriptBuf::new_p2tr(secp, pk.0.x_only_public_key().0, None))
        }
        (ScriptKind::Wpkh, StaticKey::Compressed(pk)) => {
            Ok(ScriptBuf::new_p2wpkh(&pk.wpubkey_hash()))
        }
        (ScriptKind::Wpkh, StaticKey::XOnly(_)) => Err(WalletError::InvalidDescriptor),
    }
}

/// Appends the key and derivation path segment into `out`.
fn push_key_body(out: &mut String, key: &KeySpec, single: Option<KeychainKind>) {
    match key {
        KeySpec::Static(StaticKey::XOnly(pk)) => out.push_str(&pk.to_string()),
        KeySpec::Static(StaticKey::Compressed(pk)) => out.push_str(&pk.to_string()),
        KeySpec::Ranged {
            xpub,
            prefix,
            external_branch,
            internal_branch,
        } => {
            out.push_str(&xpub.to_string());
            for step in prefix {
                out.push('/');
                push_child(out, *step);
            }
            push_branch_suffix(out, *external_branch, *internal_branch, single);
            out.push_str("/*");
        }
    }
}

/// Appends a single-chain or multipath `<ext;int>` branch selector before `/*`.
fn push_branch_suffix(
    out: &mut String,
    external: Option<ChildNumber>,
    internal: Option<ChildNumber>,
    single: Option<KeychainKind>,
) {
    match (single, external, internal) {
        (Some(KeychainKind::External), Some(ext), _) | (None, Some(ext), None) => {
            out.push('/');
            push_child(out, ext);
        }
        (Some(KeychainKind::Internal), _, Some(int)) => {
            out.push('/');
            push_child(out, int);
        }
        (None, Some(ext), Some(int)) => {
            out.push_str("/<");
            push_child(out, ext);
            out.push(';');
            push_child(out, int);
            out.push('>');
        }
        _ => {}
    }
}

/// Appends one canonical BIP-380 child index using `'` for hardened steps.
fn push_child(out: &mut String, child: ChildNumber) {
    match child {
        ChildNumber::Normal { index } => out.push_str(&index.to_string()),
        ChildNumber::Hardened { index } => {
            out.push_str(&index.to_string());
            out.push('\'');
        }
    }
}
