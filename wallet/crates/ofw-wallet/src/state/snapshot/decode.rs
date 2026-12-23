use bitcoin::hashes::Hash;
use bitcoin::{BlockHash, CompactTarget, Txid};

use super::{
    CONFLICTED, CORE, DISPROVED, MAGIC, MAX_SNAPSHOT_BYTES, NO_INDEX, PENDING, SNAPSHOT_VERSION,
    SPV,
};
use crate::WalletError::InvalidSnapshot;
use crate::{
    verify_raw_tx, AnchorProvenance, Checkpoint, DerivationState, KeychainKind, StoredTx, TxAnchor,
    WalletDescriptor, WalletError, WalletNetwork, WalletState, PRIOR_TIMES_LEN,
};

// One empty-script input and one empty-script output, without witness.
const MIN_RAW_BYTES: usize = 60;
const MIN_RECORD_BYTES: usize = Txid::LEN + size_of::<u32>() + MIN_RAW_BYTES + size_of::<u8>();

struct Reader<'a>(&'a [u8]);

impl WalletState {
    /// Restores one authenticated snapshot. Rechecks the headers, raw transactions, labels
    /// and cross-record invariants. The caller must authenticate the bytes before this call.
    /// A snapshot stores prior proof results but does not contain the Merkle branches.
    pub fn from_snapshot_bytes(bytes: &[u8], network: WalletNetwork) -> Result<Self, WalletError> {
        if bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(InvalidSnapshot);
        }
        let mut input = Reader(bytes);
        let mut wallet = input.wallet(network)?;
        let suffix = wallet.headers.tip().0 > wallet.headers.checkpoint().height();
        if !input.0.is_empty() || (suffix && wallet.tip != wallet.headers.tip()) {
            return Err(InvalidSnapshot);
        }
        let edges = crate::state::relations::Relations::new(&wallet.txs)?;
        let confirmed = crate::state::canonical::heights(&wallet.txs, &edges)?;
        wallet.validate_index(&confirmed, &edges)?;
        wallet.expand_scripts()?;
        // This also rejects alternate encodings, inconsistent cursors and reordered records.
        if wallet.to_snapshot_bytes() != bytes {
            return Err(InvalidSnapshot);
        }
        wallet.rebuild()?;
        Ok(wallet)
    }
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], WalletError> {
        let (field, rest) = self.0.split_at_checked(len).ok_or(InvalidSnapshot)?;
        self.0 = rest;
        Ok(field)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], WalletError> {
        self.take(N)?.try_into().map_err(|_| InvalidSnapshot)
    }

    fn number(&mut self) -> Result<u32, WalletError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn height(&mut self) -> Result<u64, WalletError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn cursor(&mut self) -> Result<Option<u32>, WalletError> {
        let value = self.number()?;
        Ok((value != NO_INDEX).then_some(value))
    }

    fn field(&mut self) -> Result<&'a [u8], WalletError> {
        let len = self.number()?;
        self.take(len as usize)
    }

    fn text(&mut self) -> Result<&'a str, WalletError> {
        std::str::from_utf8(self.field()?).map_err(|_| InvalidSnapshot)
    }

    fn block(&mut self) -> Result<(u64, BlockHash), WalletError> {
        Ok((self.height()?, BlockHash::from_byte_array(self.array()?)))
    }

    fn wallet(&mut self, network: WalletNetwork) -> Result<WalletState, WalletError> {
        if self.take(MAGIC.len())? != MAGIC || self.number()? != SNAPSHOT_VERSION {
            return Err(InvalidSnapshot);
        }
        if WalletNetwork::parse_name(self.text()?)? != network {
            return Err(WalletError::WrongNetwork);
        }
        let descriptor = WalletDescriptor::parse(self.text()?, network)?;
        let birthday = self.height()?;
        let mut derivation = DerivationState::new(descriptor, self.number()?)?;
        for branch in [KeychainKind::External, KeychainKind::Internal] {
            derivation.restore_cursors(branch, self.cursor()?, self.cursor()?)?;
        }
        let tip = self.block()?;
        let cp = self.checkpoint(network)?;
        let mut wallet = WalletState::new(derivation, birthday, cp)?;
        wallet.tip = tip;
        let count = self.number()? as usize;
        let len = count
            .checked_mul(bitcoin::block::Header::SIZE)
            .ok_or(InvalidSnapshot)?;
        wallet
            .headers
            .apply_headers(cp.height() + 1, self.take(len)?.as_chunks().0)?;
        self.transactions(&mut wallet)?;
        self.labels(&mut wallet)?;
        Ok(wallet)
    }

    fn labels(&mut self, wallet: &mut WalletState) -> Result<(), WalletError> {
        // The store counts one final newline beyond the canonical export.
        let export = self.text()?;
        if export.len() >= crate::bip329::MAX_STORE_BYTES
            || export.lines().nth(crate::MAX_BIP329_RECORDS).is_some()
        {
            return Err(InvalidSnapshot);
        }
        wallet.labels.import_jsonl(export)?;
        Ok(())
    }

    fn checkpoint(&mut self, network: WalletNetwork) -> Result<Checkpoint, WalletError> {
        let (height, hash) = self.block()?;
        let bits = CompactTarget::from_consensus(self.number()?);
        let time = self.number()?;
        if height == 0 {
            let cp = Checkpoint::genesis(network);
            if (hash, bits, time) != (cp.hash(), cp.bits(), cp.time()) {
                return Err(InvalidSnapshot);
            }
            return Ok(cp);
        }
        let mut prior = [0; PRIOR_TIMES_LEN];
        for timestamp in &mut prior {
            *timestamp = self.number()?;
        }
        Checkpoint::new(network, height, hash, bits, time, prior)
    }

    fn transactions(&mut self, wallet: &mut WalletState) -> Result<(), WalletError> {
        let count = self.number()? as usize;
        let room = self
            .0
            .len()
            .checked_sub(size_of::<u32>())
            .ok_or(InvalidSnapshot)?;
        if count > room / MIN_RECORD_BYTES {
            return Err(InvalidSnapshot);
        }
        for _ in 0..count {
            let id = Txid::from_byte_array(self.array()?);
            let verified = verify_raw_tx(self.field()?, Some(id))?;
            let [status] = self.array()?;
            let mut entry = match status & !DISPROVED {
                CONFLICTED => StoredTx::conflicted(verified),
                PENDING => StoredTx::pending(verified, self.flag()?, self.flag()?),
                tag @ (CORE | SPV) if status == tag => StoredTx {
                    anchor: Some(self.anchor(tag)?),
                    ..StoredTx::pending(verified, false, false)
                },
                _ => return Err(InvalidSnapshot),
            };
            entry.disproved = status & DISPROVED != 0;
            if wallet.txs.insert(id, entry).is_some() {
                return Err(InvalidSnapshot);
            }
        }
        Ok(())
    }

    fn flag(&mut self) -> Result<bool, WalletError> {
        match self.array()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(InvalidSnapshot),
        }
    }

    fn anchor(&mut self, tag: u8) -> Result<TxAnchor, WalletError> {
        let provenance = if tag == CORE {
            AnchorProvenance::CoreConfirmed
        } else {
            AnchorProvenance::SpvVerified {
                tx_index: self.height()?,
            }
        };
        let (height, block_hash) = self.block()?;
        Ok(TxAnchor {
            height,
            block_hash,
            provenance,
        })
    }
}
