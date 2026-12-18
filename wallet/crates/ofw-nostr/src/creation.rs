//! Stateless creation checks. The signing channel itself must come from
//! the wallet's trusted access structure id or from the pinned link.
use crate::{
    channel::{Channel, ChannelSecret, Scope},
    message::{ChannelInitData, KeyPurpose, ParticipantShares},
    wire::Wire,
    Error, Result,
};
use hmac::{Hmac, Mac};
use ofw_secret::{wipe, Secret};
use secp256k1::{PublicKey, Scalar, Secp256k1, SecretKey};
use sha2::{Digest, Sha256, Sha512};
use std::collections::{BTreeMap, BTreeSet};

const ACCESS_TAG: &[u8] = b"ACCESS_STRUCTURE_ID";
const APP_CHILD: u32 = 0;

/// Trusted local facts used to check a signing-channel creation.
pub struct Wallet<'a> {
    access_hash: [u8; 32],
    /// Expected purpose of the wallet key.
    pub purpose: KeyPurpose,
    /// Which saved share assignments the creation must match.
    pub owners: Owners<'a>,
}

/// Owner checks available to creators and other members.
pub enum Owners<'a> {
    /// A creator requires the full map, including coordinators without devices.
    Exact(&'a [ParticipantShares]),
    /// Other members require only their saved assignments.
    Known(&'a [ParticipantShares]),
}

impl<'a> Wallet<'a> {
    /// Retain a digest for comparison, since the access id itself grants
    /// access to the channel. The signing secret uses only half a digest.
    pub fn new(access_id: &[u8; 32], purpose: KeyPurpose, owners: Owners<'a>) -> Self {
        Self {
            access_hash: Sha256::digest(access_id).into(),
            purpose,
            owners,
        }
    }

    fn matches(&self, init: &ChannelInitData) -> bool {
        if self.purpose != init.purpose {
            return false;
        }
        let expected = match self.owners {
            Owners::Known(entries) | Owners::Exact(entries) => entries,
        };
        if crate::message::check_participants(expected).is_err() {
            return false;
        }
        let actual = roster(&init.participants);
        match self.owners {
            Owners::Exact(entries) => roster(entries) == actual,
            Owners::Known(entries) => entries.iter().all(|p| {
                p.share_indices.iter().all(|index| {
                    actual
                        .get(&p.pubkey)
                        .is_some_and(|indices| indices.contains(index))
                })
            }),
        }
    }
}

type Roster = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>;

fn roster(entries: &[ParticipantShares]) -> Roster {
    entries
        .iter()
        .map(|p| (p.pubkey, p.share_indices.iter().copied().collect()))
        .collect()
}

impl Channel {
    /// The caller must additionally check the signed event's id against any pin.
    pub(crate) fn check_wallet(
        &self,
        data: &ChannelInitData,
        wallet: Option<&Wallet<'_>>,
    ) -> Result<()> {
        let Scope::Signing(pin) = self.scope() else {
            return Err(Error::Event);
        };
        let access = data.access_structure_id()?;
        let id = access.as_bytes().try_into().map_err(|_| Error::Key)?;
        let derived = ChannelSecret::signing(id).channel(self.scope());
        if self.id() != derived.id() {
            return Err(Error::Key);
        }
        match wallet {
            Some(w) if w.access_hash == <[u8; 32]>::from(Sha256::digest(id)) && w.matches(data) => {
                Ok(())
            }
            None if pin.is_some() => Ok(()),
            _ => Err(Error::Event),
        }
    }
}

impl ChannelInitData {
    /// Derive the signing secret from the application polynomial.
    pub fn signing_secret(&self) -> Result<ChannelSecret> {
        let id = self.access_structure_id()?;
        Ok(ChannelSecret::signing(
            id.as_bytes().try_into().map_err(|_| Error::Key)?,
        ))
    }

    /// Move the constant term to m/0. No count precedes the coefficients.
    pub fn access_structure_id(&self) -> Result<Secret> {
        self.check()?;
        let (root, rest) = self.root_shared_key.split_first().ok_or(Error::Key)?;
        let key = PublicKey::from_slice(root).map_err(|_| Error::Key)?;
        let app = key
            .add_exp_tweak(&Secp256k1::verification_only(), &app_tweak(root)?)
            .map_err(|_| Error::Key)?;
        let mut hash = Sha256::new()
            .chain_update([ACCESS_TAG.len() as u8])
            .chain_update(ACCESS_TAG)
            .chain_update(app.serialize());
        for coefficient in rest {
            hash.update(coefficient);
        }
        let mut id: [u8; 32] = hash.finalize().into();
        let secret = Secret::from_bytes(&id);
        wipe(&mut id);
        Ok(secret)
    }
}

fn app_tweak(root: &[u8; 33]) -> Result<Scalar> {
    let mut mac = Hmac::<Sha512>::new_from_slice(&[0; 32]).map_err(|_| Error::Key)?;
    mac.update(root);
    mac.update(&APP_CHILD.to_be_bytes());
    let mut output = mac.finalize().into_bytes();
    let mut left = [0; 32];
    left.copy_from_slice(&output[..32]);
    wipe(&mut output);
    let result = reduce(left);
    wipe(&mut left);
    result
}

// Draft 0.1 reduces even the rare HMAC output at or above the order.
// Split that public tweak into two valid parts and let libsecp add them.
fn reduce(mut value: [u8; 32]) -> Result<Scalar> {
    if let Ok(s) = Scalar::from_be_bytes(value) {
        return Ok(s);
    }
    const HIGH_BIT: u8 = 0x80;
    let mut high = [0; 32];
    high[0] = HIGH_BIT;
    value[0] &= !HIGH_BIT;
    let low = Scalar::from_be_bytes(value).map_err(|_| Error::Key)?;
    let top = SecretKey::from_slice(&high).map_err(|_| Error::Key)?;
    Ok(top
        .add_tweak(&low)
        .map(Scalar::from)
        .unwrap_or(Scalar::ZERO))
}
