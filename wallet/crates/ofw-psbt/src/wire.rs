//! The bitcoin decoder reads one packet from a stream. The wallet consumes
//! the whole file and rejects fields reserved for version 2.

#[cfg(test)]
mod tests;
mod transaction;

use bitcoin::consensus::{encode::VarInt, Decodable};
use bitcoin::Psbt;
use ofw_codec::base64;

use crate::{Error, Result};

/// Maximum size of a wallet PSBT in bytes (1 MiB).
pub const MAX_PSBT_BYTES: usize = 1024 * 1024;
const GROUP_BYTES: usize = 3;
const GROUP_CHARS: usize = 4;
/// Maximum length of its padded base64 representation.
pub const MAX_BASE64_BYTES: usize = MAX_PSBT_BYTES.div_ceil(GROUP_BYTES) * GROUP_CHARS;

pub(crate) fn clipboard(text: &str) -> Result<Vec<u8>> {
    if text.len() > MAX_BASE64_BYTES {
        return Err(Error::TooLarge);
    }
    // At the last quartet, the padding determines whether the bytes still fit.
    let padding = text.len() - text.trim_end_matches('=').len();
    let bytes = text.len() / GROUP_CHARS * GROUP_BYTES;
    if bytes.saturating_sub(padding) > MAX_PSBT_BYTES {
        return Err(Error::TooLarge);
    }
    base64::decode(text).map_err(|_| Error::Base64)
}

pub(crate) fn decode(mut bytes: &[u8]) -> Result<Psbt> {
    if bytes.len() > MAX_PSBT_BYTES {
        return Err(Error::TooLarge);
    }
    check_lengths(bytes)?;
    let p = Psbt::deserialize_from_reader(&mut bytes).map_err(|_| Error::Encoding)?;
    check_xpub_depth(&p)?;
    if !bytes.is_empty() || p.version != 0 {
        return Err(Error::Encoding);
    }
    Ok(p)
}

pub(crate) fn check_xpub_depth(p: &Psbt) -> Result<()> {
    if p.xpub
        .iter()
        .any(|(key, (_, path))| usize::from(key.depth) != path.len())
    {
        return Err(Error::Encoding);
    }
    Ok(())
}

// Empty maps and tiny fields cost much more in memory than on the wire.
// Allow the selector's largest standard transactions, including small outputs.
const MAX_INPUTS: usize = 2048;
const MAX_OUTPUTS: usize = 12_000;
const MAX_PAIRS: usize = 16_384;

#[derive(Default)]
struct Budget {
    pairs: usize,
    leaves: usize,
    script_bytes: usize,
}

#[derive(Clone, Copy)]
enum Map {
    Global,
    Input,
    Output,
}

fn check_lengths(bytes: &[u8]) -> Result<()> {
    let mut rest = bytes.strip_prefix(b"psbt\xff").ok_or(Error::Encoding)?;
    let mut budget = Budget::default();
    let (inputs, outputs) = budget.map(&mut rest, Map::Global)?.ok_or(Error::Encoding)?;
    if inputs > MAX_INPUTS || outputs > MAX_OUTPUTS {
        return Err(Error::Encoding);
    }
    for _ in 0..inputs {
        budget.map(&mut rest, Map::Input)?;
    }
    for _ in 0..outputs {
        budget.map(&mut rest, Map::Output)?;
    }
    finished(rest)
}

const PROPRIETARY: u64 = 0xfc;
const NON_WITNESS_UTXO: u64 = 0;
const WITNESS_UTXO: u64 = 1;
const FINAL_WITNESS: u64 = 8;
const INPUT_ORIGIN: u64 = 0x16;
const TAP_TREE: u64 = 6;
const OUTPUT_ORIGIN: u64 = 7;
const TAP_KEY_SIG: u64 = 0x13;
const TAP_SCRIPT_SIG: u64 = 0x14;

impl Budget {
    fn map(&mut self, rest: &mut &[u8], kind: Map) -> Result<Option<(usize, usize)>> {
        const UNSIGNED_TX: u64 = 0;
        let mut counts = None;
        loop {
            let mut key = take(rest)?;
            if key.is_empty() {
                return Ok(counts);
            }
            self.pairs += 1;
            if self.pairs > MAX_PAIRS {
                return Err(Error::Encoding);
            }
            let tag = compact(&mut key)?;
            if tag == PROPRIETARY {
                take(&mut key)?;
                compact(&mut key)?;
            }
            let value = take(rest)?;
            match (kind, tag) {
                (Map::Global, UNSIGNED_TX) if counts.is_none() => {
                    counts = Some(transaction::scan(value, false)?);
                }
                (Map::Global, UNSIGNED_TX) => return Err(Error::Encoding),
                _ => self.field(kind, tag, value)?,
            }
        }
    }

    // Every decoded leaf retains its own branch. Limit the aggregate cost
    // even if the sender splits leaves among many small output trees.
    fn tree(&mut self, mut bytes: &[u8]) -> Result<()> {
        const MAX_DEPTH: u8 = 32;
        const MAX_LEAVES: usize = 256;
        const MAX_SCRIPT_BYTES: usize = 65_536;
        while !bytes.is_empty() {
            let [depth, _version, tail @ ..] = bytes else {
                return Err(Error::Encoding);
            };
            bytes = tail;
            self.leaves += 1;
            self.script_bytes += take(&mut bytes)?.len();
            if *depth > MAX_DEPTH
                || self.leaves > MAX_LEAVES
                || self.script_bytes > MAX_SCRIPT_BYTES
            {
                return Err(Error::Encoding);
            }
        }
        Ok(())
    }

    fn field(&mut self, kind: Map, tag: u64, mut value: &[u8]) -> Result<()> {
        use Map::*;
        match (kind, tag) {
            // BIP 370 reserves these fields for version 2.
            (Global, 2..=6) | (Input, 0x0e..=0x12) | (Output, 3..=4) => Err(Error::Encoding),
            (Input, NON_WITNESS_UTXO) => transaction::scan(value, true).map(|_| ()),
            (Input, WITNESS_UTXO) => transaction::output(&mut value).and_then(|_| finished(value)),
            (Input, FINAL_WITNESS) => {
                transaction::witness(&mut value).and_then(|_| finished(value))
            }
            (Output, TAP_TREE) => self.tree(value),
            (Input, INPUT_ORIGIN) | (Output, OUTPUT_ORIGIN) => tap_origin(value),
            // The library would silently drop an explicit default sighash byte.
            (Input, TAP_KEY_SIG | TAP_SCRIPT_SIG)
                if value.len() == crate::SIGNATURE_BYTES + 1 && value.last() == Some(&0) =>
            {
                Err(Error::Encoding)
            }
            _ => Ok(()),
        }
    }
}

fn tap_origin(mut value: &[u8]) -> Result<()> {
    const HASH_BYTES: usize = 32;
    const WORD: usize = 4;
    let hashes = count(&mut value)?;
    skip(
        &mut value,
        hashes.checked_mul(HASH_BYTES).ok_or(Error::Encoding)?,
    )?;
    if value.is_empty() || !value.len().is_multiple_of(WORD) {
        return Err(Error::Encoding);
    }
    Ok(())
}

fn finished(rest: &[u8]) -> Result<()> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(Error::Encoding)
    }
}

fn compact(rest: &mut &[u8]) -> Result<u64> {
    let VarInt(n) = VarInt::consensus_decode(rest).map_err(|_| Error::Encoding)?;
    Ok(n)
}

fn count(rest: &mut &[u8]) -> Result<usize> {
    let n = usize::try_from(compact(rest)?).map_err(|_| Error::Encoding)?;
    if n > rest.len() {
        return Err(Error::Encoding);
    }
    Ok(n)
}

fn take<'a>(rest: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = count(rest)?;
    let (field, tail) = rest.split_at_checked(len).ok_or(Error::Encoding)?;
    *rest = tail;
    Ok(field)
}

fn skip(rest: &mut &[u8], bytes: usize) -> Result<()> {
    *rest = rest.get(bytes..).ok_or(Error::Encoding)?;
    Ok(())
}
