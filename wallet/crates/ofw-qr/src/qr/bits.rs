//! This module encodes QR segments, picks a version and pads byte streams (ISO/IEC 18004,
//! section 7.4).

use super::tables::{block_layout, MAX_VERSION, MIN_VERSION};
use super::{EcLevel, QrEncodeError};

const ALNUM_TABLE: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
const PAD_BYTES: [u8; 2] = [0xEC, 0x11];
const MODE_INDICATOR_BITS: usize = 4;
const TERMINATOR_MAX_BITS: usize = 4;
/// Version 40-L holds at most 7,089 numeric digits, so no longer input fits any QR code. The
/// check runs first, so oversized input fails without a per-byte mode scan.
const MAX_INPUT_LEN: usize = 7_089;

#[cfg(test)]
thread_local! {
    /// Counts mode scans, so a test can see oversized input fail before one starts.
    static MODE_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Encoding mode for one QR data segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Numeric,
    Alphanumeric,
    Byte,
}

impl Mode {
    fn indicator(self) -> u32 {
        match self {
            Self::Numeric => 0b0001,
            Self::Alphanumeric => 0b0010,
            Self::Byte => 0b0100,
        }
    }
}

/// Maps an ASCII byte in the 45-character QR alphanumeric set to its code value `0..=44`.
pub(crate) fn alnum_code(byte: u8) -> Option<u16> {
    ALNUM_TABLE
        .iter()
        .position(|&entry| entry == byte)
        .and_then(|pos| u16::try_from(pos).ok())
}

/// Maps a QR alphanumeric value `0..=44` back to its ASCII byte.
pub(crate) fn alnum_char(code: u16) -> Option<u8> {
    ALNUM_TABLE.get(usize::from(code)).copied()
}

/// Returns the character-count bit width for `(mode, version)` (ISO/IEC 18004, Table 3).
pub(crate) fn char_count_bits(mode: Mode, version: u8) -> usize {
    match (mode, version) {
        (Mode::Numeric, 1..=9) => 10,
        (Mode::Numeric, 10..=26) => 12,
        (Mode::Numeric, _) => 14,
        (Mode::Alphanumeric, 1..=9) => 9,
        (Mode::Alphanumeric, 10..=26) => 11,
        (Mode::Alphanumeric, _) => 13,
        (Mode::Byte, 1..=9) => 8,
        (Mode::Byte, _) => 16,
    }
}

/// Picks the narrowest single-segment mode that represents every byte in `data`.
pub(crate) fn choose_mode(data: &[u8]) -> Mode {
    #[cfg(test)]
    MODE_SCANS.with(|c| c.set(c.get() + 1));
    if data.is_empty() {
        return Mode::Byte;
    }
    if data.iter().all(u8::is_ascii_digit) {
        Mode::Numeric
    } else if data.iter().all(|&b| alnum_code(b).is_some()) {
        Mode::Alphanumeric
    } else {
        Mode::Byte
    }
}

fn payload_bits(mode: Mode, len: usize) -> Option<usize> {
    match mode {
        Mode::Numeric => {
            let tail = match len % 3 {
                0 => 0,
                1 => 4,
                _ => 7,
            };
            (len / 3).checked_mul(10)?.checked_add(tail)
        }
        Mode::Alphanumeric => (len / 2).checked_mul(11)?.checked_add((len % 2) * 6),
        Mode::Byte => len.checked_mul(8),
    }
}

/// Selects the smallest version from `min_version` through 40 that holds `data`.
pub(crate) fn pick_version(
    data: &[u8],
    ec_level: EcLevel,
    min_version: u8,
) -> Result<(u8, Mode), QrEncodeError> {
    if !(MIN_VERSION..=MAX_VERSION).contains(&min_version) {
        return Err(QrEncodeError::BadVersion);
    }
    if data.len() > MAX_INPUT_LEN {
        return Err(QrEncodeError::TooLong);
    }
    let mode = choose_mode(data);
    let body_bits = payload_bits(mode, data.len()).ok_or(QrEncodeError::TooLong)?;
    for version in min_version..=MAX_VERSION {
        let header_bits = MODE_INDICATOR_BITS + char_count_bits(mode, version);
        let needed = body_bits
            .checked_add(header_bits)
            .ok_or(QrEncodeError::TooLong)?;
        let cap_bits = block_layout(version, ec_level).data_codewords() * 8;
        if needed <= cap_bits {
            return Ok((version, mode));
        }
    }
    Err(QrEncodeError::TooLong)
}

struct BitWriter {
    bytes: Vec<u8>,
    bit_len: usize,
}

impl BitWriter {
    fn with_capacity(byte_cap: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(byte_cap),
            bit_len: 0,
        }
    }

    fn push_bits(&mut self, value: u32, count: usize) {
        for shift in (0..count).rev() {
            let bit = ((value >> shift) & 1) as u8;
            let pos_in_byte = self.bit_len % 8;
            if pos_in_byte == 0 {
                self.bytes.push(bit << 7);
            } else if let Some(last) = self.bytes.last_mut() {
                *last |= bit << (7 - pos_in_byte);
            }
            self.bit_len += 1;
        }
    }
}

fn write_numeric(writer: &mut BitWriter, data: &[u8]) {
    for chunk in data.chunks(3) {
        let val = chunk
            .iter()
            .fold(0u32, |acc, &b| acc * 10 + u32::from(b.saturating_sub(b'0')));
        let bits = match chunk.len() {
            3 => 10,
            2 => 7,
            _ => 4,
        };
        writer.push_bits(val, bits);
    }
}

fn write_alphanumeric(writer: &mut BitWriter, data: &[u8]) {
    for chunk in data.chunks(2) {
        match chunk {
            [first, second] => {
                let a = u32::from(alnum_code(*first).unwrap_or(0));
                let b = u32::from(alnum_code(*second).unwrap_or(0));
                writer.push_bits(a * 45 + b, 11);
            }
            [only] => {
                let a = u32::from(alnum_code(*only).unwrap_or(0));
                writer.push_bits(a, 6);
            }
            _ => {}
        }
    }
}

fn finish_padding(writer: &mut BitWriter, data_cap: usize) {
    let cap_bits = data_cap * 8;
    let term_bits = cap_bits
        .saturating_sub(writer.bit_len)
        .min(TERMINATOR_MAX_BITS);
    writer.push_bits(0, term_bits);
    let pad_bits = (8 - (writer.bit_len % 8)) % 8;
    writer.push_bits(0, pad_bits);
    let mut pad_idx = 0;
    while writer.bytes.len() < data_cap {
        writer.bytes.push(PAD_BYTES[pad_idx % PAD_BYTES.len()]);
        pad_idx += 1;
    }
}

/// Encodes `data` into the exact padded data codeword stream for `(version, ec_level)`.
pub(crate) fn encode_data_codewords(
    data: &[u8],
    version: u8,
    ec_level: EcLevel,
    mode: Mode,
) -> Vec<u8> {
    let data_cap = block_layout(version, ec_level).data_codewords();
    let mut writer = BitWriter::with_capacity(data_cap);
    writer.push_bits(mode.indicator(), MODE_INDICATOR_BITS);
    writer.push_bits(data.len() as u32, char_count_bits(mode, version));
    match mode {
        Mode::Numeric => write_numeric(&mut writer, data),
        Mode::Alphanumeric => write_alphanumeric(&mut writer, data),
        Mode::Byte => {
            for &byte in data {
                writer.push_bits(u32::from(byte), 8);
            }
        }
    }
    finish_padding(&mut writer, data_cap);
    writer.bytes
}

#[cfg(test)]
#[path = "bits_tests.rs"]
mod tests;
