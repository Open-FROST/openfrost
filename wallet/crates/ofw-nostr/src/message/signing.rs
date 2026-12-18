use super::*;
use crate::{
    event::{Id, Tags},
    Random,
};
use ofw_secret::Secret;

const HARDENED: u32 = 1 << 31;
const SEGWIT_V1: u32 = 0;
const TXID_LENGTH: u64 = 32;

record!(
    /// A receive address shared with the wallet group.
    ReceiveAddressPayload {
        /// Normal index on the external branch.
        derivation_index: u32,
        /// Message for the other coordinators.
        memo: String,
    },
    |v: &ReceiveAddressPayload| require(v.derivation_index < HARDENED)
);

record!(
    /// Public nonce pairs offered by a participant for one share.
    ParticipantBinonces {
        /// Share contributing to this session.
        share_index: ShareIndex,
        /// One pair per sign item in signing order.
        binonces: Vec<[u8;66]>,
    },
    check_binonces);

fn check_binonces(entry: &ParticipantBinonces) -> Result<()> {
    scalar(entry.share_index, false)?;
    for nonce in &entry.binonces {
        point(&nonce[..33], false)?;
        point(&nonce[33..], false)?;
    }
    Ok(())
}

record!(
    /// The partial signatures contributed by one share.
    ParticipantSignatureShares {
        /// Share contributing to this session.
        share_index: ShareIndex,
        /// One scalar per sign item in signing order.
        signature_shares: Vec<[u8;32]>,
    },
    |v:&ParticipantSignatureShares|{
    scalar(v.share_index,false)?;
    v.signature_shares.iter().try_for_each(|s|scalar(*s,true))
});

/// Shared only with the other coordinators. Never pass it to a signer.
pub struct Randomness(Secret);
crate::redact!(Randomness);
impl Randomness {
    /// Draw fresh coordinator randomness for one request.
    pub fn generate(rng: &mut Random<'_>) -> Result<Self> {
        let mut bytes = Secret::zeroed(32);
        rng(bytes.as_mut_bytes()).map_err(|_| Error::Entropy)?;
        Ok(Self(bytes))
    }
    #[cfg(test)]
    pub(crate) fn from_bytes(bytes: &[u8; 32]) -> Self {
        Self(Secret::from_bytes(bytes))
    }
}

#[cfg(test)]
impl PartialEq for Randomness {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_bytes() == other.0.as_bytes()
    }
}

impl Wire for Randomness {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(Secret::from_bytes(r.take(32)?)))
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.append(self.0.as_bytes())
    }
}

variants!(
/// Signing-channel protocol messages in wire order.
SigningMessage {
    /// Begin a signing session.
    0 => Request {
        /// The task proposed for approval.
        sign_task: WireSignTask,
        /// Message for the other coordinators.
        message: String,
        /// Coordinator randomness withheld from all signers.
        randomness: Randomness,
    },
    /// Offer public nonces for a request.
    1 => Offer {
        /// One pair per sign item in signing order.
        binonces: Vec<ParticipantBinonces>,
    },
    /// Return a partial signature for each item.
    2 => Partial {
        /// Ordered ids of the offers used by this session.
        offer_subset: Vec<Id>,
        /// One scalar per sign item in signing order.
        signature_shares: ParticipantSignatureShares,
    },
    /// Cancel the referenced request.
    3 => Cancel,
});

variants!(
/// The requested work, before approval or wallet authorization.
WireSignTask {
    /// Sign a test message.
    0 => Test {
        /// Text of the test message.
        message: String,
    },
    /// Sign a Nostr event digest.
    1 => Nostr {
        /// Unsigned Nostr event with the proposed author, event id and signing digest.
        event: UnsignedEvent,
    },
    /// Sign the owned inputs in a Bitcoin transaction.
    2 => BitcoinTransaction {
        /// Unsigned transaction template with ownership hints for each input and output.
        transaction: TransactionTemplate,
    },
});

record!(
    /// A Nostr signing task. The caller must check the digest and the expected key.
    UnsignedEvent {
        /// Lowercase hex event id.
        id: String,
        /// The proposed x-only author key.
        pubkey: [u8;32],
        /// Signed Unix timestamp in seconds.
        created_at: i64,
        /// Nostr event kind.
        kind: u64,
        /// Ordered event tags.
        tags: Tags,
        /// Text of the proposed event.
        content: String,
        /// The proposed 32-byte signing digest.
        hash_bytes: Vec<u8>,
    },
    |e:&UnsignedEvent|{
    require(crate::event::lower_hex::<32>(&e.id).is_ok())?;
    require(secp256k1::XOnlyPublicKey::from_slice(&e.pubkey).is_ok())?;
    require(e.hash_bytes.len()==32)
});

record!(
/// Unsigned Bitcoin transaction and ownership hints.
TransactionTemplate {
    /// Bitcoin transaction version.
    version: i32,
    /// Consensus lock time.
    lock_time: u32,
    /// Inputs in transaction order.
    inputs: Vec<Input>,
    /// Outputs in transaction order.
    outputs: Vec<Output>,
});
record!(
/// One previous output to spend.
Input {
    /// The output to spend.
    outpoint: Outpoint,
    /// Amount in satoshis.
    value: u64,
    /// Script or local derivation information.
    owner: SpkOwner,
    /// Consensus sequence number.
    sequence: u32,
});
record!(
/// One transaction destination.
Output {
    /// Amount in satoshis.
    value: u64,
    /// Script or local derivation information.
    owner: SpkOwner,
});

#[cfg_attr(test, derive(PartialEq))]
/// A Bitcoin output reference with the transaction id in internal byte order.
pub struct Outpoint {
    /// Internal byte order.
    pub txid: [u8; 32],
    /// Zero-based output index.
    pub vout: u32,
}

impl Wire for Outpoint {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        require(r.get::<u64>()? == TXID_LENGTH)?;
        Ok(Self {
            txid: r.get()?,
            vout: r.get()?,
        })
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.put(&TXID_LENGTH)?;
        w.put(&self.txid)?;
        w.put(&self.vout)
    }
}

variants!(
    /// The derivation of the script for an input or output.
    SpkOwner {
        /// Spend or pay a foreign script.
        0 => Foreign {
            /// Raw scriptPubKey.
            script: Vec<u8>,
        },
        /// Use a script derived by this wallet.
        1 => Local {
            /// Compressed master application key and chain code.
            master_appkey: [u8;65],
            /// Path from the master application key.
            bip32_path: BitcoinBip32Path,
        },
    },
    |o:&SpkOwner|match o {
    SpkOwner::Foreign{..}=>Ok(()),
    SpkOwner::Local{master_appkey,..}=>point(&master_appkey[..33],false),
});

variants!(
/// The address branch of a Bitcoin account.
Keychain {
    /// Receiving addresses.
    0 => External,
    /// Change addresses.
    1 => Internal,
});
record!(
    /// A normal-index Segwit v1 derivation path.
    BitcoinBip32Path {
        /// Segwit v1 account selector.
        account_kind: u32,
        /// Normal account number.
        account_index: u32,
        /// External or change branch.
        keychain: Keychain,
        /// Normal address index.
        address_index: u32,
    },
    |p: &BitcoinBip32Path| require(
        p.account_kind == SEGWIT_V1 && p.account_index < HARDENED && p.address_index < HARDENED
    )
);
