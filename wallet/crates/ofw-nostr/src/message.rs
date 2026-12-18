//! Draft 0.1 bincode payloads. Fields called ids stay byte arrays on the
//! wire, including the synthetic ids in the published vectors. A decoder
//! cannot establish membership, ownership or the validity of a proof.

use crate::{
    wire::{Reader, Wire, Writer},
    Error, Result,
};
use secp256k1::{PublicKey, Scalar};
use std::collections::BTreeSet;

// Peek at fixed lengths on a copy of the cursor. The ordinary field reader
// charges the budget once and keeps the same field order as the writer.
macro_rules! record {
    ($(#[$docs:meta])* $name:ident { $($(#[$fd:meta])* $field:ident : $ty:ty $(=> $width:expr)?),+ $(,)? } $(, $validate:expr)?) => {
        #[cfg_attr(test,derive(PartialEq))]
        $(#[$docs])*
        pub struct $name {$($(#[$fd])* pub $field:$ty),+}
        impl Wire for $name {
            fn read(r:&mut Reader<'_>)->Result<Self> {
                Ok(Self{$($field: {
                    $(require(r.clone().length()? == $width)?;)?
                    r.get()?
                }),+})
            }
            fn write(&self,w:&mut Writer)->Result<()> {
                $(w.put(&self.$field)?;)+
                Ok(())
            }
            $(fn check(&self)->Result<()> {($validate)(self)})?
        }
    }
}

macro_rules! variants {
    ($(#[$docs:meta])* $name:ident { $($(#[$vd:meta])* $index:literal => $variant:ident $({$($(#[$fd:meta])* $field:ident:$ty:ty),+ $(,)?})?),+ $(,)? } $(, $validate:expr)?) => {
        #[cfg_attr(test,derive(PartialEq))]
        $(#[$docs])*
        pub enum $name { $($(#[$vd])* $variant $({$($(#[$fd])* $field:$ty),+})?),+ }
        impl Wire for $name {
            fn read(r:&mut Reader<'_>)->Result<Self> {
                match r.get::<u32>()? {
                    $($index=>Ok(Self::$variant $({$($field:r.get()?),+})?),)+
                    _=>Err(Error::Message),
                }
            }
            fn write(&self,w:&mut Writer)->Result<()> {
                match self {
                    $(Self::$variant $({$($field),+})? => {
                        w.put(&($index as u32))?;
                        $($(w.put($field)?;)+)?
                    })+
                }
                Ok(())
            }
            $(fn check(&self)->Result<()> {($validate)(self)})?
        }
    }
}

mod polynomial;
pub use polynomial::{MasterAppKey, RootPolynomial, SharePoint};
mod lobby;
mod signing;
pub use lobby::*;
pub use signing::*;

/// A compressed curve point. Only specified fields admit the zero encoding.
pub type Point = [u8; 33];
/// The big-endian scalar identifying one share.
pub type ShareIndex = [u8; 32];
/// A device identifier in compressed public-key format.
pub type DeviceId = [u8; 33];

fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Message)
    }
}

fn point(bytes: &[u8], zero: bool) -> Result<()> {
    require((zero && bytes == [0; 33]) || PublicKey::from_slice(bytes).is_ok())
}

fn scalar(bytes: [u8; 32], zero: bool) -> Result<()> {
    require((zero || bytes != [0; 32]) && Scalar::from_be_bytes(bytes).is_ok())
}

fn small_index(index: &ShareIndex) -> Result<()> {
    require(index[..28] == [0; 28] && index[28..] != [0; 4])
}

#[derive(Clone, Copy, PartialEq, Eq)]
/// Bitcoin networks in Frostsnap wire order.
pub enum Network {
    /// Bitcoin mainnet.
    Bitcoin,
    /// Testnet3.
    Testnet,
    /// Testnet4.
    Testnet4,
    /// Bitcoin signet.
    Signet,
    /// Local regression test network.
    Regtest,
}
const NETWORKS: [Network; 5] = [
    Network::Bitcoin,
    Network::Testnet,
    Network::Testnet4,
    Network::Signet,
    Network::Regtest,
];

#[derive(Clone, Copy, PartialEq, Eq)]
/// The application that may use a shared key.
pub enum KeyPurpose {
    /// Test messages only.
    Test,
    /// Bitcoin transactions on the indicated network.
    Bitcoin(Network),
    /// Nostr events.
    Nostr,
}

impl Wire for KeyPurpose {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        match r.get::<u32>()? {
            0 => Ok(Self::Test),
            1 => NETWORKS
                .get(r.get::<u32>()? as usize)
                .copied()
                .map(Self::Bitcoin)
                .ok_or(Error::Message),
            2 => Ok(Self::Nostr),
            _ => Err(Error::Message),
        }
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Test => w.put(&0u32),
            Self::Bitcoin(network) => {
                w.put(&1u32)?;
                w.put(&(*network as u32))
            }
            Self::Nostr => w.put(&2u32),
        }
    }
}

record!(
/// Keygen host metadata.
LobbyChannelMetadata {
    /// Human-readable wallet name.
    key_name: String,
    /// Intended use of the key.
    purpose: KeyPurpose,
});
record!(
/// Recovery leader metadata.
RecoveryChannelMetadata {
    /// Human-readable wallet name.
    key_name: String,
    /// Intended use of the key.
    purpose: KeyPurpose,
    /// Optional threshold to try during recovery.
    threshold_hint: Option<u16>,
});
record!(
    /// The share assignments of one coordinator.
    ParticipantShares {
        /// The coordinator's Nostr key bytes. This field does not establish a signing identity.
        pubkey: [u8;32],
        /// The share indexes assigned to this coordinator.
        share_indices: Vec<ShareIndex>,
    },
    |p: &ParticipantShares| p.check_indices(&mut BTreeSet::new())
);

impl ParticipantShares {
    fn check_indices(&self, seen: &mut BTreeSet<ShareIndex>) -> Result<()> {
        for index in &self.share_indices {
            small_index(index)?;
            require(seen.insert(*index))?;
        }
        Ok(())
    }
}

record!(
    /// Signing-channel creation data bound to a wallet or pinned creation event.
    ChannelInitData {
        /// Human-readable wallet name.
        key_name: String,
        /// Intended use of the key.
        purpose: KeyPurpose,
        /// Root public polynomial, kept in wiping storage.
        root_shared_key: RootPolynomial,
        /// Coordinator roster with share assignments.
        participants: Vec<ParticipantShares>,
    },
    check_creation);

fn check_creation(init: &ChannelInitData) -> Result<()> {
    init.root_shared_key.check()?;
    check_participants(&init.participants)
}

pub(crate) fn check_participants(participants: &[ParticipantShares]) -> Result<()> {
    let mut members = BTreeSet::new();
    let mut indices = BTreeSet::new();
    for member in participants {
        require(members.insert(member.pubkey))?;
        member.check_indices(&mut indices)?;
    }
    Ok(())
}

record!(
    /// A contribution from one selected device.
    KeygenProtocolMessage {
        /// Contributing device id.
        from: DeviceId,
        /// The contribution for this round.
        payload: RemoteKeygenPayload,
    },
    |m: &KeygenProtocolMessage| point(&m.from, false)
);

variants!(
    /// One round of the distributed key generation protocol.
    RemoteKeygenPayload {
        /// Supply commitments and encrypted shares.
        0 => Input {
            /// Polynomial commitments.
            com: Vec<Point>,
            /// Proof of possession.
            pop: [u8;64],
            /// Encrypted contributions for the other devices.
            encrypted_shares: Vec<[u8;32]>,
            /// Public encryption nonce.
            encryption_nonce: Point,
        },
        /// Certify the shared result.
        1 => Certification {
            /// Certification proof point.
            gamma: Point,
            /// Certification challenge.
            challenge: [u8;32],
            /// Certification response scalar.
            response: [u8;32],
        },
        /// Confirm the session hash.
        2 => Ack {
            /// Digest of the keygen session.
            session_hash: [u8;32],
        },
    },
    check_dkg);

fn check_proof_encoding(pop: &[u8; 64]) -> Result<()> {
    let ([nonce, response], _) = pop.as_chunks::<32>() else {
        return Err(Error::Message);
    };
    secp256k1::XOnlyPublicKey::from_slice(nonce).map_err(|_| Error::Message)?;
    scalar(*response, true)
}

fn check_dkg(payload: &RemoteKeygenPayload) -> Result<()> {
    match payload {
        RemoteKeygenPayload::Input {
            com,
            pop,
            encrypted_shares,
            encryption_nonce,
        } => {
            check_proof_encoding(pop)?;
            for c in com {
                point(c, false)?;
            }
            for s in encrypted_shares {
                scalar(*s, true)?;
            }
            point(encryption_nonce, false)
        }
        RemoteKeygenPayload::Certification {
            gamma, response, ..
        } => {
            point(gamma, false)?;
            scalar(*response, true)
        }
        RemoteKeygenPayload::Ack { .. } => Ok(()),
    }
}
