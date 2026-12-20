//! The bitcoin decoder reads one packet from a stream. The wallet consumes
//! the whole file and rejects fields reserved for version 2.

use std::ops::RangeInclusive;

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

// BIP 370 field types forbidden in v0, reported as unknowns by bitcoin.
const GLOBAL_V2: RangeInclusive<u8> = 0x02..=0x06;
const INPUT_V2: RangeInclusive<u8> = 0x0e..=0x12;
const OUTPUT_V2: RangeInclusive<u8> = 0x03..=0x04;

pub(crate) fn decode(mut bytes: &[u8]) -> Result<Psbt> {
    if bytes.len() > MAX_PSBT_BYTES {
        return Err(Error::TooLarge);
    }
    let explicit_default = check_lengths(bytes)?;
    let p = Psbt::deserialize_from_reader(&mut bytes).map_err(|_| Error::Encoding)?;
    if !bytes.is_empty()
        || explicit_default.is_some_and(|map| map <= p.inputs.len())
        || p.version != 0
        || p.unknown.keys().any(|k| GLOBAL_V2.contains(&k.type_value))
        || p.inputs
            .iter()
            .any(|i| i.unknown.keys().any(|k| INPUT_V2.contains(&k.type_value)))
        || p.outputs
            .iter()
            .any(|o| o.unknown.keys().any(|k| OUTPUT_V2.contains(&k.type_value)))
    {
        return Err(Error::Encoding);
    }
    Ok(p)
}

// Check outer lengths against the actual bytes before any map allocation.
// bitcoin reads the type as one byte. BIP 174 requires a minimal CompactSize.
// bitcoin normalizes an extra zero sighash byte. Record its first possible
// input map here, then distinguish inputs from output extensions after decode.
fn check_lengths(bytes: &[u8]) -> Result<Option<usize>> {
    const KEY_SIG: u64 = 0x13;
    const SCRIPT_SIG: u64 = 0x14;
    let mut explicit_default = None;
    let mut map = 0;
    let mut rest = bytes.strip_prefix(b"psbt\xff").ok_or(Error::Encoding)?;
    while !rest.is_empty() {
        let mut key = take(&mut rest)?;
        if key.is_empty() {
            map += 1;
            continue;
        }
        let VarInt(tag) = VarInt::consensus_decode(&mut key).map_err(|_| Error::Encoding)?;
        let value = take(&mut rest)?;
        if map > 0
            && matches!(tag, KEY_SIG | SCRIPT_SIG)
            && value.len() == crate::SIGNATURE_BYTES + 1
            && value.last() == Some(&0)
        {
            explicit_default.get_or_insert(map);
        }
    }
    Ok(explicit_default)
}

fn take<'a>(rest: &mut &'a [u8]) -> Result<&'a [u8]> {
    let VarInt(length) = VarInt::consensus_decode(rest).map_err(|_| Error::Encoding)?;
    let len = usize::try_from(length).map_err(|_| Error::Encoding)?;
    let (field, tail) = rest.split_at_checked(len).ok_or(Error::Encoding)?;
    *rest = tail;
    Ok(field)
}
