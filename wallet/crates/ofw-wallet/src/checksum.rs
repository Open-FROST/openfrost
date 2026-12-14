//! This module computes and verifies BIP-380 eight-character descriptor checksums.

use crate::WalletError;

/// BIP-380 input alphabet of 95 ASCII characters in exact specification order.
const INPUT_CHARSET: &[u8; 95] =
    b"0123456789()[],'/*abcdefgh@:$%{}IJKLMNOPQRSTUVWXYZ&+-.;<=>?!^_|~ijklmnopqrstuvwxyzABCDEFGH`#\"\\ ";

/// BIP-380 checksum alphabet (Bech32 character set).
const CHECKSUM_CHARSET: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";

/// Length of a BIP-380 descriptor checksum in ASCII characters.
const CHECKSUM_LEN: usize = 8;

/// Five generator polynomials for the BIP-380 40-bit BCH code.
const GENERATORS: [u64; 5] = [
    0xf5dee51989,
    0xa9fdca3312,
    0x1bab10e32d,
    0x3706b1677a,
    0x644d626ffd,
];

/// `compute_descriptor_checksum` returns the eight-character BIP-380 checksum for `body`.
///
/// # Errors
///
/// Any byte outside the BIP-380 input alphabet returns [`WalletError::InvalidChecksum`].
pub fn compute_descriptor_checksum(body: &str) -> Result<String, WalletError> {
    let mut state: u64 = 1;
    let mut cls: u64 = 0;
    let mut cls_count: u8 = 0;
    for byte in body.bytes() {
        let pos = input_position(byte)?;
        state = polymod(state, pos & 31);
        cls = cls * 3 + (pos >> 5);
        cls_count += 1;
        if cls_count == 3 {
            state = polymod(state, cls);
            cls = 0;
            cls_count = 0;
        }
    }
    if cls_count > 0 {
        state = polymod(state, cls);
    }
    for _ in 0..CHECKSUM_LEN {
        state = polymod(state, 0);
    }
    Ok(encode_checksum(state ^ 1))
}

/// `attach_descriptor_checksum` appends `#<checksum>` to a raw descriptor `body`.
///
/// # Errors
///
/// Any character outside the BIP-380 input alphabet returns [`WalletError::InvalidChecksum`]. A
/// body that holds `#` returns [`WalletError::InvalidDescriptor`]. A parser reads the first `#`
/// as the checksum separator, and Bitcoin Core refuses a descriptor with two `#` symbols.
pub fn attach_descriptor_checksum(body: &str) -> Result<String, WalletError> {
    if body.contains('#') {
        return Err(WalletError::InvalidDescriptor);
    }
    let checksum = compute_descriptor_checksum(body)?;
    Ok(format!("{body}#{checksum}"))
}

/// `strip_and_verify_checksum` checks an optional `#<checksum>` suffix and returns `(body, had)`.
///
/// If `#` is present, the suffix must hold exactly eight valid BIP-380 checksum characters that
/// match `body`. If `#` is absent, every byte of `desc` still validates against the BIP-380 input
/// alphabet.
///
/// # Errors
///
/// Malformed, duplicated, or mismatched checksums return [`WalletError::InvalidChecksum`].
pub fn strip_and_verify_checksum(desc: &str) -> Result<(&str, bool), WalletError> {
    if let Some((body, provided)) = desc.split_once('#') {
        if provided.len() != CHECKSUM_LEN
            || provided.contains('#')
            || !provided.bytes().all(|b| CHECKSUM_CHARSET.contains(&b))
        {
            return Err(WalletError::InvalidChecksum);
        }
        let expected = compute_descriptor_checksum(body)?;
        if expected != provided {
            return Err(WalletError::InvalidChecksum);
        }
        Ok((body, true))
    } else {
        let _ = compute_descriptor_checksum(desc)?;
        Ok((desc, false))
    }
}

/// Splits `desc` into its body and checksum when `desc` ends with `#` and eight checksum
/// characters.
pub(crate) fn split_trailing_checksum(desc: &str) -> Option<(&str, &str)> {
    let (body, suffix) = desc.rsplit_once('#')?;
    let well_formed =
        suffix.len() == CHECKSUM_LEN && suffix.bytes().all(|b| CHECKSUM_CHARSET.contains(&b));
    well_formed.then_some((body, suffix))
}

/// Advances the 40-bit BIP-380 BCH polymod state by one 5-bit symbol.
fn polymod(mut state: u64, value: u64) -> u64 {
    let top = state >> 35;
    state = ((state & 0x07_ffff_ffff) << 5) ^ value;
    for (bit, generator) in GENERATORS.iter().enumerate() {
        if ((top >> bit) & 1) != 0 {
            state ^= generator;
        }
    }
    state
}

/// Finds the BIP-380 alphabet index of one ASCII byte.
fn input_position(byte: u8) -> Result<u64, WalletError> {
    INPUT_CHARSET
        .iter()
        .position(|&candidate| candidate == byte)
        .map(|idx| idx as u64)
        .ok_or(WalletError::InvalidChecksum)
}

/// Encodes the final 40-bit BCH residue into eight Bech32 checksum characters.
fn encode_checksum(residue: u64) -> String {
    let mut out = String::with_capacity(CHECKSUM_LEN);
    for shift in (0..CHECKSUM_LEN).rev() {
        let idx = ((residue >> (shift * 5)) & 31) as usize;
        out.push(char::from(CHECKSUM_CHARSET[idx]));
    }
    out
}
