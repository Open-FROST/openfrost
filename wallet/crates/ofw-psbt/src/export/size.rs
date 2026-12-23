//! The serializer materializes a whole map before passing it to a writer.
//! Measure borrowed fields first, including CompactSize framing.

use std::collections::BTreeMap;

use bitcoin::bip32::KeySource;
use bitcoin::psbt::{raw, Input, Output};
use bitcoin::secp256k1::XOnlyPublicKey;
use bitcoin::{Psbt, TapLeafHash, VarInt};

use crate::{Error, Result, MAX_PSBT_BYTES};

const TYPE_BYTE: usize = 1;
const HASH: usize = 32;
const HASH160: usize = 20;
const X_ONLY: usize = 32;
const COMPRESSED: usize = 33;
const UNCOMPRESSED: usize = 65;
const WORD: usize = 4;

fn framed(bytes: usize) -> usize {
    bytes.saturating_add(VarInt::from(bytes).size())
}

fn source_len((_, path): &KeySource) -> usize {
    WORD * (1 + path.len())
}

struct Size(usize);

pub(super) fn measure(p: &Psbt) -> Result<usize> {
    const HEADER: usize = b"psbt\xff".len();
    // Each map has a one-byte terminator, including the global map.
    let mut size = Size(HEADER + 1 + p.inputs.len() + p.outputs.len());
    size.pair(0, p.unsigned_tx.base_size())?;
    for (key, source) in &p.xpub {
        size.pair(key.encode().len(), source_len(source))?;
    }
    size.extensions(&p.unknown, &p.proprietary)?;
    for input in &p.inputs {
        size.input(input)?;
    }
    for output in &p.outputs {
        size.output(output)?;
    }
    Ok(size.0)
}

impl Size {
    fn pair(&mut self, key_data: usize, value: usize) -> Result<()> {
        let key = framed(TYPE_BYTE.saturating_add(key_data));
        self.0 = self.0.saturating_add(key).saturating_add(framed(value));
        if self.0 > MAX_PSBT_BYTES {
            return Err(Error::TooLarge);
        }
        Ok(())
    }

    fn optional<T>(&mut self, field: &Option<T>, len: impl FnOnce(&T) -> usize) -> Result<()> {
        if let Some(value) = field {
            self.pair(0, len(value))?;
        }
        Ok(())
    }

    fn extensions(
        &mut self,
        unknown: &BTreeMap<raw::Key, Vec<u8>>,
        proprietary: &BTreeMap<raw::ProprietaryKey, Vec<u8>>,
    ) -> Result<()> {
        for (key, value) in unknown {
            self.pair(key.key.len(), value.len())?;
        }
        for (key, value) in proprietary {
            let prefix = framed(key.prefix.len());
            self.pair(
                prefix.saturating_add(TYPE_BYTE + key.key.len()),
                value.len(),
            )?;
        }
        Ok(())
    }

    fn origins<'a>(
        &mut self,
        bip32: impl Iterator<Item = &'a KeySource>,
        taproot: &BTreeMap<XOnlyPublicKey, (Vec<TapLeafHash>, KeySource)>,
    ) -> Result<()> {
        for source in bip32 {
            self.pair(COMPRESSED, source_len(source))?;
        }
        for (leaves, source) in taproot.values() {
            let count = VarInt::from(leaves.len()).size();
            self.pair(X_ONLY, count + leaves.len() * HASH + source_len(source))?;
        }
        Ok(())
    }

    fn input(&mut self, i: &Input) -> Result<()> {
        self.optional(&i.non_witness_utxo, |tx| tx.total_size())?;
        self.optional(&i.witness_utxo, |out| out.size())?;
        self.optional(&i.redeem_script, |s| s.len())?;
        self.optional(&i.witness_script, |s| s.len())?;
        self.optional(&i.final_script_sig, |s| s.len())?;
        self.optional(&i.final_script_witness, |w| w.size())?;
        self.optional(&i.tap_merkle_root, |_| HASH)?;
        self.optional(&i.tap_internal_key, |_| X_ONLY)?;
        self.origins(i.bip32_derivation.values(), &i.tap_key_origins)?;
        for (block, (script, _)) in &i.tap_scripts {
            self.pair(block.size(), script.len() + TYPE_BYTE)?;
        }
        self.signatures(i)?;
        self.preimages(i)?;
        self.extensions(&i.unknown, &i.proprietary)
    }

    fn signatures(&mut self, i: &Input) -> Result<()> {
        self.optional(&i.sighash_type, |_| WORD)?;
        self.optional(&i.tap_key_sig, |sig| sig.serialize().len())?;
        for sig in i.tap_script_sigs.values() {
            self.pair(X_ONLY + HASH, sig.serialize().len())?;
        }
        for (pk, sig) in &i.partial_sigs {
            let key = if pk.compressed {
                COMPRESSED
            } else {
                UNCOMPRESSED
            };
            self.pair(key, sig.serialize().len())?;
        }
        Ok(())
    }

    fn preimages(&mut self, i: &Input) -> Result<()> {
        for data in i
            .ripemd160_preimages
            .values()
            .chain(i.hash160_preimages.values())
        {
            self.pair(HASH160, data.len())?;
        }
        for data in i
            .sha256_preimages
            .values()
            .chain(i.hash256_preimages.values())
        {
            self.pair(HASH, data.len())?;
        }
        Ok(())
    }

    fn output(&mut self, o: &Output) -> Result<()> {
        const DEPTH_AND_VERSION: usize = 2;
        self.optional(&o.redeem_script, |s| s.len())?;
        self.optional(&o.witness_script, |s| s.len())?;
        self.optional(&o.tap_internal_key, |_| X_ONLY)?;
        self.optional(&o.tap_tree, |tree| {
            tree.script_leaves()
                .map(|leaf| DEPTH_AND_VERSION + framed(leaf.script().len()))
                .sum()
        })?;
        self.origins(o.bip32_derivation.values(), &o.tap_key_origins)?;
        self.extensions(&o.unknown, &o.proprietary)
    }
}
