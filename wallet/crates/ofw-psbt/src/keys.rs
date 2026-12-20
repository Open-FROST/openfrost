//! Read key origins from the descriptor's canonical single-branch representation.
//! The wallet independently derives every script we use.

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
    origin: KeySource,
    key: Base,
}

enum Base {
    Ranged(Xpub),
    Fixed(XOnlyPublicKey),
}

pub(crate) struct Derived {
    pub(crate) key: XOnlyPublicKey,
    pub(crate) origin: KeySource,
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
            origin,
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
            origin: source.ok_or(Error::Descriptor)?,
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
        let suffix = children(parts)?;
        let branch = xpub
            .derive_pub(secp, &suffix)
            .map_err(|_| Error::Descriptor)?;
        let (fp, path) = match source {
            Some(source) => source,
            None if xpub.depth == 0 => (xpub.fingerprint(), Default::default()),
            None => return Err(Error::Descriptor),
        };
        Ok(Self {
            origin: (fp, path.extend(suffix)),
            key: Base::Ranged(branch),
        })
    }

    fn child(
        &self,
        secp: &Secp256k1<VerifyOnly>,
        index: u32,
    ) -> Result<(XOnlyPublicKey, KeySource)> {
        match self.key {
            Base::Fixed(key) => Ok((key, self.origin.clone())),
            Base::Ranged(branch) => {
                let child = ChildNumber::from_normal_idx(index).map_err(|_| Error::Descriptor)?;
                let leaf = branch.ckd_pub(secp, child).map_err(|_| Error::Descriptor)?;
                Ok((
                    leaf.to_x_only_pub(),
                    (self.origin.0, self.origin.1.child(child)),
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
    pub(crate) fn fingerprint(&self) -> Fingerprint {
        self.external.origin.0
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
        if source.0 != self.origin.0 {
            return None;
        }
        let suffix = source.1.as_ref().strip_prefix(self.origin.1.as_ref())?;
        match (&self.key, suffix) {
            (Base::Fixed(_), []) => Some(0),
            (Base::Ranged(_), [ChildNumber::Normal { index }]) => Some(*index),
            _ => None,
        }
    }
}

impl Derived {
    pub(crate) fn matches(
        &self,
        output: &TxOut,
        key: Option<XOnlyPublicKey>,
        origins: &std::collections::BTreeMap<
            XOnlyPublicKey,
            (Vec<bitcoin::TapLeafHash>, KeySource),
        >,
    ) -> bool {
        self.output == *output
            && key == Some(self.key)
            && (origins.is_empty()
                || origins.len() == 1
                    && origins.get(&self.key).is_some_and(|(leaves, origin)| {
                        leaves.is_empty() && origin == &self.origin
                    }))
    }
}
