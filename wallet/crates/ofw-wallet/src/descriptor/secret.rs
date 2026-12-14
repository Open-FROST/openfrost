//! This module detects and refuses extended private keys, WIF secrets, and BIP-38 encrypted
//! private keys without constructing unzeroized private-key objects.
//!
//! A candidate window must start with a Base58 prefix that every encoding of its kind shares, so
//! ordinary Base58 text costs no decode. Candidate Base58Check payloads are decoded into a fixed
//! stack array, verified with SHA-256d, and wiped unconditionally via [`ofw_secret::wipe`] before
//! returning. One scan decodes at most [`MAX_CANDIDATE_DECODES`] candidates. A scan that needs one
//! more refuses its input, so decoy candidates can never hide a later secret.

use ofw_secret::wipe;
use sha2::{Digest, Sha256};

/// Maximum candidate Base58Check decodes per input scan. A scan that needs more refuses the input.
const MAX_CANDIDATE_DECODES: usize = 256;

/// Base58 length of every BIP-32 or SLIP-132 extended private key (82 bytes with the 4-byte checksum).
const XPRV_LEN: usize = 111;

/// Base58 length of every uncompressed WIF secret (37 bytes with the 4-byte checksum).
const WIF_UNCOMPRESSED_LEN: usize = 51;

/// Base58 length of every compressed WIF secret (38 bytes with the 4-byte checksum).
const WIF_COMPRESSED_LEN: usize = 52;

/// Base58 length of every BIP-38 encrypted private key (a 39-byte payload and a 4-byte checksum).
const BIP38_LEN: usize = 58;

/// BIP-38 two-byte version prefixes, without and with EC multiplication.
const BIP38_VERSIONS: [[u8; 2]; 2] = [[0x01, 0x42], [0x01, 0x43]];

/// This decides whether one candidate window decodes to a secret, and wipes what it decoded.
type Decoder = fn(&str) -> bool;

/// Known extended private key human-readable prefixes refused on watch-only inputs.
const XPRV_PREFIXES: [&str; 10] = [
    "xprv", "tprv", "yprv", "zprv", "Yprv", "Zprv", "uprv", "vprv", "Uprv", "Vprv",
];

/// BIP-32 and SLIP-132 4-byte extended private key version prefixes.
const XPRV_VERSIONS: [[u8; 4]; 10] = [
    [0x04, 0x88, 0xAD, 0xE4], // xprv
    [0x04, 0x35, 0x83, 0x94], // tprv
    [0x04, 0x9D, 0x78, 0x78], // yprv
    [0x04, 0xB2, 0x43, 0x0C], // zprv
    [0x02, 0x95, 0xB0, 0x05], // Yprv
    [0x02, 0xAA, 0x7A, 0x99], // Zprv
    [0x04, 0x4A, 0x4E, 0x28], // uprv
    [0x04, 0x5F, 0x18, 0xBC], // vprv
    [0x02, 0x42, 0x85, 0xB5], // Uprv
    [0x02, 0x57, 0x50, 0x48], // Vprv
];

/// Reports whether any alphanumeric token inside `text` holds secret key material.
///
/// The answer is also `true` when the scan runs out of its decode budget before it can clear
/// every candidate.
pub(crate) fn contains_secret_key_material(text: &str) -> bool {
    let mut budget = MAX_CANDIDATE_DECODES;
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .any(|tok| token_holds_secret(tok, &mut budget))
}

fn token_holds_secret(token: &str, budget: &mut usize) -> bool {
    XPRV_PREFIXES.iter().any(|p| token.starts_with(p))
        || holds_glued_xprv(token, budget)
        || holds_prefixed_secret(token, budget)
}

/// Checks each mid-token extended private key prefix, because a valid public key can hold such a
/// prefix.
fn holds_glued_xprv(token: &str, budget: &mut usize) -> bool {
    XPRV_PREFIXES.iter().any(|prefix| {
        token
            .match_indices(prefix)
            .filter(|&(idx, _)| idx > 0)
            .filter_map(|(idx, _)| token.get(idx..idx + XPRV_LEN))
            .any(|window| refuses_candidate(window, budget, is_wiped_base58_xprv))
    })
}

/// Checks every window that starts with a WIF or BIP-38 prefix, standalone or glued to other
/// text.
fn holds_prefixed_secret(token: &str, budget: &mut usize) -> bool {
    let bytes = token.as_bytes();
    (0..bytes.len()).any(|start| {
        prefixed_window(&bytes[start..]).is_some_and(|(len, is_secret)| {
            token
                .get(start..start + len)
                .is_some_and(|window| refuses_candidate(window, budget, is_secret))
        })
    })
}

/// Returns the window length and the decoder when `head` starts with a WIF or BIP-38 prefix.
///
/// Every BIP-38 key with a BIP-38 flag byte starts with `6P`.
fn prefixed_window(head: &[u8]) -> Option<(usize, Decoder)> {
    match head {
        [b'6', b'P', ..] => Some((BIP38_LEN, is_wiped_base58_bip38)),
        _ => wif_window_len(head).map(|len| (len, is_wiped_base58_wif as Decoder)),
    }
}

/// Returns the WIF length for a window when `head` starts with a two-character WIF prefix.
///
/// Mainnet WIFs start with `5H` to `5K` (uncompressed) or `Kw` to `L5` (compressed). Testnet WIFs
/// start with `91` to `93` (uncompressed) or `cM` to `cW` (compressed).
fn wif_window_len(head: &[u8]) -> Option<usize> {
    match head {
        [b'5', b'H'..=b'K', ..] | [b'9', b'1'..=b'3', ..] => Some(WIF_UNCOMPRESSED_LEN),
        [b'K', b'w'..=b'z', ..] | [b'L', b'1'..=b'5', ..] | [b'c', b'M'..=b'W', ..] => {
            Some(WIF_COMPRESSED_LEN)
        }
        _ => None,
    }
}

/// Decodes one Base58 candidate under the scan budget. An exhausted budget refuses the input.
fn refuses_candidate(window: &str, budget: &mut usize, is_secret: Decoder) -> bool {
    if !is_all_base58(window) {
        return false;
    }
    let Some(left) = budget.checked_sub(1) else {
        return true;
    };
    *budget = left;
    is_secret(window)
}

fn is_all_base58(text: &str) -> bool {
    text.bytes().all(|b| base58_digit(b).is_some())
}

fn is_wiped_base58_wif(token: &str) -> bool {
    let mut buf = [0u8; 38];
    let found = decode_base58_into(token, &mut buf).is_some_and(|start| {
        let slice = &buf[start..];
        let valid_len = (slice.len() == 37) || (slice.len() == 38 && slice[33] == 0x01);
        valid_len && matches!(slice[0], 0x80 | 0xef) && verify_wiped_checksum(slice)
    });
    wipe(&mut buf);
    found
}

fn is_wiped_base58_bip38(token: &str) -> bool {
    let mut buf = [0u8; 43];
    let found = decode_base58_into(token, &mut buf).is_some_and(|start| {
        let slice = &buf[start..];
        slice.len() == 43
            && BIP38_VERSIONS.iter().any(|ver| slice[..2] == ver[..])
            && verify_wiped_checksum(slice)
    });
    wipe(&mut buf);
    found
}

fn is_wiped_base58_xprv(token: &str) -> bool {
    let mut buf = [0u8; 82];
    let found = decode_base58_into(token, &mut buf).is_some_and(|start| {
        let slice = &buf[start..];
        slice.len() == 82
            && XPRV_VERSIONS.iter().any(|ver| slice[..4] == ver[..])
            && verify_wiped_checksum(slice)
    });
    wipe(&mut buf);
    found
}

fn verify_wiped_checksum(data: &[u8]) -> bool {
    if data.len() < 5 {
        return false;
    }
    let split = data.len() - 4;
    let mut d1: [u8; 32] = Sha256::digest(&data[..split]).into();
    let mut d2: [u8; 32] = Sha256::digest(d1).into();
    let ok = d2[..4] == data[split..];
    wipe(&mut d1);
    wipe(&mut d2);
    ok
}

fn decode_base58_into(input: &str, out: &mut [u8]) -> Option<usize> {
    let zeros = input.bytes().take_while(|&b| b == b'1').count();
    for b in input.bytes() {
        let mut carry = u32::from(base58_digit(b)?);
        for slot in out.iter_mut().rev() {
            carry += u32::from(*slot) * 58;
            *slot = (carry & 0xff) as u8;
            carry >>= 8;
        }
        if carry != 0 {
            return None;
        }
    }
    let first_nz = out.iter().position(|&b| b != 0).unwrap_or(out.len());
    first_nz.checked_sub(zeros)
}

fn base58_digit(byte: u8) -> Option<u8> {
    match byte {
        b'1'..=b'9' => Some(byte - b'1'),
        b'A'..=b'H' => Some(byte - b'A' + 9),
        b'J'..=b'N' => Some(byte - b'J' + 17),
        b'P'..=b'Z' => Some(byte - b'P' + 22),
        b'a'..=b'k' => Some(byte - b'a' + 33),
        b'm'..=b'z' => Some(byte - b'm' + 44),
        _ => None,
    }
}

#[cfg(test)]
#[path = "secret_tests.rs"]
mod tests;
