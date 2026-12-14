//! This module parses numeric, alphanumeric and byte QR segments (ISO/IEC 18004, section 7.4).

use crate::qr::bits::{alnum_char, char_count_bits, Mode};

/// Version 40-L numeric QR codes carry at most this many bytes.
pub(crate) const MAX_PAYLOAD_BYTES: usize = 7_089;

const MODE_TERMINATOR: u32 = 0b0000;
const MODE_NUMERIC: u32 = 0b0001;
const MODE_ALPHANUMERIC: u32 = 0b0010;
const MODE_BYTE: u32 = 0b0100;

struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
    total_bits: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            bit_pos: 0,
            total_bits: data.len().saturating_mul(8),
        }
    }

    fn remaining(&self) -> usize {
        self.total_bits.saturating_sub(self.bit_pos)
    }

    fn read_bits(&mut self, count: usize) -> Option<u32> {
        if count > 32 || count > self.remaining() {
            return None;
        }
        let mut val = 0u32;
        for _ in 0..count {
            let byte = self.data.get(self.bit_pos / 8).copied()?;
            let bit = u32::from((byte >> (7 - (self.bit_pos % 8))) & 1);
            val = (val << 1) | bit;
            self.bit_pos += 1;
        }
        Some(val)
    }
}

fn check_capacity(out: &[u8], add: usize) -> Option<()> {
    if out.len().checked_add(add)? > MAX_PAYLOAD_BYTES {
        return None;
    }
    Some(())
}

fn push_numeric_group(reader: &mut BitReader<'_>, digits: usize, out: &mut Vec<u8>) -> Option<()> {
    let (bits, limit) = match digits {
        3 => (10, 999u32),
        2 => (7, 99),
        _ => (4, 9),
    };
    let val = reader.read_bits(bits)?;
    if val > limit {
        return None;
    }
    if digits == 3 {
        out.push(b'0' + (val / 100) as u8);
    }
    if digits >= 2 {
        out.push(b'0' + ((val / 10) % 10) as u8);
    }
    out.push(b'0' + (val % 10) as u8);
    Some(())
}

fn read_numeric(reader: &mut BitReader<'_>, version: u8, out: &mut Vec<u8>) -> Option<()> {
    let count = reader.read_bits(char_count_bits(Mode::Numeric, version))? as usize;
    check_capacity(out, count)?;
    for _ in 0..(count / 3) {
        push_numeric_group(reader, 3, out)?;
    }
    let tail = count % 3;
    if tail > 0 {
        push_numeric_group(reader, tail, out)?;
    }
    Some(())
}

fn read_alphanumeric(reader: &mut BitReader<'_>, version: u8, out: &mut Vec<u8>) -> Option<()> {
    let count = reader.read_bits(char_count_bits(Mode::Alphanumeric, version))? as usize;
    check_capacity(out, count)?;
    for _ in 0..(count / 2) {
        let val = reader.read_bits(11)?;
        if val > 2_024 {
            return None;
        }
        out.push(alnum_char((val / 45) as u16)?);
        out.push(alnum_char((val % 45) as u16)?);
    }
    if count % 2 == 1 {
        let val = reader.read_bits(6)?;
        out.push(alnum_char(val as u16)?);
    }
    Some(())
}

fn read_bytes(reader: &mut BitReader<'_>, version: u8, out: &mut Vec<u8>) -> Option<()> {
    let count = reader.read_bits(char_count_bits(Mode::Byte, version))? as usize;
    check_capacity(out, count)?;
    if count.checked_mul(8)? > reader.remaining() {
        return None;
    }
    out.reserve(count);
    for _ in 0..count {
        out.push(reader.read_bits(8)? as u8);
    }
    Some(())
}

/// Represents the outcome of decoding one QR bit stream or module grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DecodeOutcome {
    /// The symbol decoded to non-empty payload bytes.
    Payload(Vec<u8>),
    /// The symbol decoded cleanly but carried zero payload bytes.
    Empty,
    /// Header, Reed-Solomon or segment checks rejected the symbol.
    Failed,
}

/// Parses numeric, alphanumeric and byte segments from de-interleaved `data` for `version`.
///
/// Empty payloads return [`DecodeOutcome::Empty`], including all-zero streams and zero-count
/// segments before the terminator.
pub(crate) fn parse_segments(data: &[u8], version: u8) -> DecodeOutcome {
    let mut reader = BitReader::new(data);
    let mut out = Vec::new();
    while reader.remaining() >= 4 {
        let Some(mode) = reader.read_bits(4) else {
            return DecodeOutcome::Failed;
        };
        let ok = match mode {
            MODE_TERMINATOR => break,
            MODE_NUMERIC => read_numeric(&mut reader, version, &mut out).is_some(),
            MODE_ALPHANUMERIC => read_alphanumeric(&mut reader, version, &mut out).is_some(),
            MODE_BYTE => read_bytes(&mut reader, version, &mut out).is_some(),
            _ => false,
        };
        if !ok {
            return DecodeOutcome::Failed;
        }
    }
    if out.is_empty() {
        DecodeOutcome::Empty
    } else {
        DecodeOutcome::Payload(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::bits::{encode_data_codewords, Mode};
    use crate::qr::EcLevel;

    #[test]
    fn parses_numeric_alphanumeric_and_byte_segments() {
        let num = encode_data_codewords(b"01234567", 1, EcLevel::M, Mode::Numeric);
        assert_eq!(
            parse_segments(&num, 1),
            DecodeOutcome::Payload(b"01234567".to_vec())
        );

        let alnum = encode_data_codewords(b"UR:TEST/1-2", 1, EcLevel::L, Mode::Alphanumeric);
        assert_eq!(
            parse_segments(&alnum, 1),
            DecodeOutcome::Payload(b"UR:TEST/1-2".to_vec())
        );

        let bytes = encode_data_codewords(b"hello!", 1, EcLevel::L, Mode::Byte);
        assert_eq!(
            parse_segments(&bytes, 1),
            DecodeOutcome::Payload(b"hello!".to_vec())
        );
    }

    #[test]
    fn refuses_out_of_range_values_truncated_counts_and_unsupported_modes() {
        let bad_num = [0b0001_0000, 0b0000_1111, 0b1110_1000, 0x00];
        assert_eq!(parse_segments(&bad_num, 1), DecodeOutcome::Failed);

        let bad_alnum = [0b0010_0000, 0b0001_0111, 0b1110_1001, 0x00];
        assert_eq!(parse_segments(&bad_alnum, 1), DecodeOutcome::Failed);

        let truncated_bytes = [0b0100_0011, 0b0010_0000, 0x41, 0x42];
        assert_eq!(parse_segments(&truncated_bytes, 1), DecodeOutcome::Failed);

        for mode_nibble in [0b0111u8, 0b1000, 0b0011, 0b0101, 0b1001] {
            let stream = [mode_nibble << 4, 0, 0, 0];
            assert_eq!(
                parse_segments(&stream, 1),
                DecodeOutcome::Failed,
                "mode {mode_nibble:#06b}"
            );
        }

        let exact_num = [0b0001_0000, 0b0000_1100, 0b0111_1011];
        assert_eq!(
            parse_segments(&exact_num, 1),
            DecodeOutcome::Payload(b"123".to_vec())
        );
    }

    #[test]
    fn refuses_empty_payloads_from_all_zero_and_zero_count_streams() {
        assert_eq!(parse_segments(&[0u8; 19], 1), DecodeOutcome::Empty);
        assert_eq!(parse_segments(&[], 1), DecodeOutcome::Empty);

        let zero_num = [0b0001_0000, 0x00, 0x00];
        let zero_alnum = [0b0010_0000, 0x00, 0x00];
        let zero_byte = [0b0100_0000, 0x00, 0xEC, 0x11];
        // Byte(0) at bits 0..12, Numeric(0) at bits 12..26 and 0000 terminator at bits 26..30.
        let two_zero_segments = [0x40, 0x01, 0x00, 0x00];
        // Byte(0) at bits 0..12 and Byte(0) at bits 12..24 exhaust the stream with no terminator.
        let two_zero_no_term = [0x40, 0x04, 0x00];
        assert_eq!(parse_segments(&zero_num, 1), DecodeOutcome::Empty);
        assert_eq!(parse_segments(&zero_alnum, 1), DecodeOutcome::Empty);
        assert_eq!(parse_segments(&zero_byte, 1), DecodeOutcome::Empty);
        assert_eq!(parse_segments(&two_zero_segments, 1), DecodeOutcome::Empty);
        assert_eq!(parse_segments(&two_zero_no_term, 1), DecodeOutcome::Empty);
        assert_eq!(
            parse_segments(&[0x40, 0x0F, 0x00, 0x00], 1),
            DecodeOutcome::Failed
        );

        let empty_encoded = encode_data_codewords(b"", 1, EcLevel::L, Mode::Byte);
        assert_eq!(parse_segments(&empty_encoded, 1), DecodeOutcome::Empty);
    }

    #[test]
    fn accepts_nonzero_bits_and_pad_bytes_after_terminator() {
        // Numeric "5" (18 bits) + 0000 terminator (4 bits) + nonzero 11 trailing bits + pad bytes.
        let sloppy_tail = [0x10, 0x05, 0x43, 0xEC, 0x11, 0xFF];
        assert_eq!(
            parse_segments(&sloppy_tail, 1),
            DecodeOutcome::Payload(b"5".to_vec())
        );

        // A zero-count segment followed by a non-empty segment still decodes its payload.
        let empty_then_byte = [0x40, 0x04, 0x01, 0x41, 0x0F, 0xEC];
        assert_eq!(
            parse_segments(&empty_then_byte, 1),
            DecodeOutcome::Payload(b"A".to_vec())
        );
    }
}
