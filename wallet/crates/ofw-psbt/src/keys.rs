//! Read key origins from the descriptor's canonical single-branch representation.
//! The wallet independently derives every script we use.

use std::collections::BTreeMap;

use bitcoin::bip32::{ChildNumber, Fingerprint, KeySource, Xpub};
use bitcoin::secp256k1::{PublicKey, Secp256k1, VerifyOnly, XOnlyPublicKey};
use bitcoin::{Amount, ScriptBuf, TxOut};
use ofw_wallet::{DerivationState, KeychainKind, ScriptKind, WalletDescriptor};

use crate::{Error, Result};

pub(crate) struct Keys {
    wallet: DerivationState,
    secp: Secp256k1<VerifyOnly>,
    external: Branch,
    internal: Option<Branch>,
}

struct Branch {
    origin: Option<KeySource>,
    key: Base,
}

enum Base {
    Ranged(Xpub),
    Fixed(XOnlyPublicKey),
}

type Origins = BTreeMap<XOnlyPublicKey, (Vec<bitcoin::TapLeafHash>, KeySource)>;

pub(crate) struct Derived {
    pub(crate) key: XOnlyPublicKey,
    pub(crate) origins: Origins,
    pub(crate) output: TxOut,
}

impl Keys {
    pub(crate) fn new(descriptor: &WalletDescriptor) -> Result<Self> {
        if descriptor.script_kind() != ScriptKind::Tr {
            return Err(Error::Descriptor);
        }
        let secp = Secp256k1::verification_only();
        let parse = |kind| {
            descriptor
                .to_keychain_string(kind)
                .map(|text| Branch::parse(&text, &secp))
                .transpose()
        };
        let external = parse(KeychainKind::External)?.ok_or(Error::Descriptor)?;
        let internal = parse(KeychainKind::Internal)?;
        const MIN_LOOKAHEAD: u32 = 1;
        let wallet = DerivationState::new(descriptor.clone(), MIN_LOOKAHEAD)
            .map_err(|_| Error::Descriptor)?;
        Ok(Self {
            wallet,
            secp,
            external,
            internal,
        })
    }

    pub(crate) fn derive(&self, kind: KeychainKind, index: u32, value: u64) -> Result<Derived> {
        let script_pubkey = self
            .wallet
            .script_at(kind, index)
            .map_err(|_| Error::Descriptor)?;
        let branch = match kind {
            KeychainKind::External => &self.external,
            KeychainKind::Internal => self.internal.as_ref().ok_or(Error::Descriptor)?,
        };
        let (key, origin) = branch.child(&self.secp, index)?;
        if ScriptBuf::new_p2tr(&self.secp, key, None) != script_pubkey {
            return Err(Error::Descriptor);
        }
        let output = TxOut {
            value: Amount::from_sat(value),
            script_pubkey,
        };
        Ok(Derived {
            key,
            origins: origin
                .map(|source| (key, (vec![], source)))
                .into_iter()
                .collect(),
            output,
        })
    }
}

impl Branch {
    fn parse(text: &str, secp: &Secp256k1<VerifyOnly>) -> Result<Self> {
        let (body, _) = text.split_once('#').ok_or(Error::Descriptor)?;
        let spec = body
            .strip_prefix("tr(")
            .and_then(|s| s.strip_suffix(')'))
            .ok_or(Error::Descriptor)?;
        let (source, key) = match spec.strip_prefix('[') {
            Some(rest) => {
                let (path, key) = rest.split_once(']').ok_or(Error::Descriptor)?;
                (Some(origin(path)?), key)
            }
            None => (None, spec),
        };
        if let Some(ranged) = key.strip_suffix("/*") {
            return Self::ranged(ranged, source, secp);
        }
        let fixed = key
            .parse::<XOnlyPublicKey>()
            .or_else(|_| key.parse::<PublicKey>().map(|pk| pk.x_only_public_key().0))
            .map_err(|_| Error::Descriptor)?;
        Ok(Self {
            origin: source,
            key: Base::Fixed(fixed),
        })
    }

    fn ranged(text: &str, source: Option<KeySource>, secp: &Secp256k1<VerifyOnly>) -> Result<Self> {
        let mut parts = text.split('/');
        let xpub: Xpub = parts
            .next()
            .ok_or(Error::Descriptor)?
            .parse()
            .map_err(|_| Error::Descriptor)?;
        if source
            .as_ref()
            .is_some_and(|(_, path)| path.len() != usize::from(xpub.depth))
        {
            return Err(Error::Descriptor);
        }
        let suffix = children(parts)?;
        let branch = xpub
            .derive_pub(secp, &suffix)
            .map_err(|_| Error::Descriptor)?;
        let source =
            source.or_else(|| (xpub.depth == 0).then(|| (xpub.fingerprint(), Default::default())));
        Ok(Self {
            origin: source.map(|(fp, path)| (fp, path.extend(suffix))),
            key: Base::Ranged(branch),
        })
    }

    fn child(
        &self,
        secp: &Secp256k1<VerifyOnly>,
        index: u32,
    ) -> Result<(XOnlyPublicKey, Option<KeySource>)> {
        match self.key {
            Base::Fixed(key) => Ok((key, self.origin.clone())),
            Base::Ranged(branch) => {
                let child = ChildNumber::from_normal_idx(index).map_err(|_| Error::Descriptor)?;
                let leaf = branch.ckd_pub(secp, child).map_err(|_| Error::Descriptor)?;
                Ok((
                    leaf.to_x_only_pub(),
                    self.origin
                        .as_ref()
                        .map(|(fp, path)| (*fp, path.child(child))),
                ))
            }
        }
    }
}

fn origin(text: &str) -> Result<KeySource> {
    let mut parts = text.split('/');
    let fp: Fingerprint = parts
        .next()
        .ok_or(Error::Descriptor)?
        .parse()
        .map_err(|_| Error::Descriptor)?;
    Ok((fp, children(parts)?.into()))
}

fn children<'a>(parts: impl Iterator<Item = &'a str>) -> Result<Vec<ChildNumber>> {
    parts
        .map(|s| s.parse().map_err(|_| Error::Descriptor))
        .collect()
}
impl Keys {
    pub(crate) fn claims(&self, source: &KeySource) -> bool {
        self.external
            .origin
            .as_ref()
            .is_some_and(|(fp, _)| *fp == source.0)
    }

    pub(crate) fn locate(&self, source: &KeySource) -> Result<(KeychainKind, u32)> {
        if let Some(index) = self.internal.as_ref().and_then(|b| b.index(source)) {
            return Ok((KeychainKind::Internal, index));
        }
        let index = self.external.index(source).ok_or(Error::Change)?;
        Ok((KeychainKind::External, index))
    }
}

impl Branch {
    fn index(&self, source: &KeySource) -> Option<u32> {
        let (fp, path) = self.origin.as_ref()?;
        if source.0 != *fp {
            return None;
        }
        let suffix = source.1.as_ref().strip_prefix(path.as_ref())?;
        match (&self.key, suffix) {
            (Base::Fixed(_), []) => Some(0),
            (Base::Ranged(_), [ChildNumber::Normal { index }]) => Some(*index),
            _ => None,
        }
    }
}

impl Derived {
    // Extra origins for unrelated keys cannot prove or disprove wallet ownership.
    pub(crate) fn matches_origins(
        &self,
        keys: &Keys,
        tap: &Origins,
        bip32: &BTreeMap<PublicKey, KeySource>,
    ) -> bool {
        tap.iter().all(|(pk, entry)| {
            if *pk == self.key || keys.claims(&entry.1) {
                self.origins.get(pk) == Some(entry)
            } else {
                true
            }
        }) && bip32
            .iter()
            .all(|(pk, source)| pk.x_only_public_key().0 != self.key && !keys.claims(source))
    }
}
