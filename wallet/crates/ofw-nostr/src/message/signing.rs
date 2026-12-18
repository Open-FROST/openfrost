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
    ReceiveAddressPayload {
        derivation_index: u32,
        memo: String
    },
    |v: &ReceiveAddressPayload| require(v.derivation_index < HARDENED)
);

record!(ParticipantBinonces {share_index:ShareIndex,binonces:Vec<[u8;66]>},check_binonces);

fn check_binonces(entry: &ParticipantBinonces) -> Result<()> {
    scalar(entry.share_index, false)?;
    for nonce in &entry.binonces {
        point(&nonce[..33], false)?;
        point(&nonce[33..], false)?;
    }
    Ok(())
}

record!(ParticipantSignatureShares {
    share_index:ShareIndex,signature_shares:Vec<[u8;32]>,
},|v:&ParticipantSignatureShares|{
    scalar(v.share_index,false)?;
    v.signature_shares.iter().try_for_each(|s|scalar(*s,true))
});

/// Shared only with the other coordinators. Never pass it to a signer.
pub struct Randomness(Secret);
crate::redact!(Randomness);
impl Randomness {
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

variants!(SigningMessage {
    0=>Request{sign_task:WireSignTask,message:String,randomness:Randomness},
    1=>Offer{binonces:Vec<ParticipantBinonces>},
    2=>Partial{offer_subset:Vec<Id>,signature_shares:ParticipantSignatureShares},
    3=>Cancel,
});

variants!(WireSignTask {
    0=>Test{message:String},
    1=>Nostr{event:UnsignedEvent},
    2=>BitcoinTransaction{transaction:TransactionTemplate},
});

record!(UnsignedEvent {
    id:String,pubkey:[u8;32],created_at:i64,kind:u64,tags:Tags,
    content:String,hash_bytes:Vec<u8>,
},|e:&UnsignedEvent|{
    require(crate::event::lower_hex::<32>(&e.id).is_ok())?;
    require(secp256k1::XOnlyPublicKey::from_slice(&e.pubkey).is_ok())?;
    require(e.hash_bytes.len()==32)
});

record!(TransactionTemplate{version:i32,lock_time:u32,inputs:Vec<Input>,outputs:Vec<Output>});
record!(Input {
    outpoint: Outpoint,
    value: u64,
    owner: SpkOwner,
    sequence: u32
});
record!(Output {
    value: u64,
    owner: SpkOwner
});

#[cfg_attr(test, derive(PartialEq))]
pub struct Outpoint {
    /// Internal byte order.
    pub txid: [u8; 32],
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

variants!(SpkOwner {
    0=>Foreign{script:Vec<u8>},
    1=>Local{master_appkey:[u8;65],bip32_path:BitcoinBip32Path},
},|o:&SpkOwner|match o {
    SpkOwner::Foreign{..}=>Ok(()),
    SpkOwner::Local{master_appkey,..}=>point(&master_appkey[..33],false),
});

variants!(Keychain {0=>External,1=>Internal});
record!(
    BitcoinBip32Path {
        account_kind: u32,
        account_index: u32,
        keychain: Keychain,
        address_index: u32,
    },
    |p: &BitcoinBip32Path| require(
        p.account_kind == SEGWIT_V1 && p.account_index < HARDENED && p.address_index < HARDENED
    )
);
