//! Format BCH(15, 5) and version BCH(18, 6) information codewords (ISO/IEC 18004, Annex C and D).

use super::tables::{MAX_VERSION, MIN_VERSION};
use super::EcLevel;

const FORMAT_MASK: u16 = 0x5412;
const FORMAT_GEN: u16 = 0x537;
const VERSION_GEN: u32 = 0x1F25;
const FIRST_VERSION_INFO: u8 = 7;

/// Returns the 15 coordinates of format copy 1, from bit 14 (MSB) to bit 0 (LSB).
pub(crate) fn format_coords_primary() -> [(usize, usize); 15] {
    [
        (0, 8),
        (1, 8),
        (2, 8),
        (3, 8),
        (4, 8),
        (5, 8),
        (7, 8),
        (8, 8),
        (8, 7),
        (8, 5),
        (8, 4),
        (8, 3),
        (8, 2),
        (8, 1),
        (8, 0),
    ]
}

/// Returns the 15 coordinates of format copy 2, from bit 14 (MSB) to bit 0 (LSB).
pub(crate) fn format_coords_secondary(size: usize) -> [(usize, usize); 15] {
    [
        (8, size - 1),
        (8, size - 2),
        (8, size - 3),
        (8, size - 4),
        (8, size - 5),
        (8, size - 6),
        (8, size - 7),
        (size - 8, 8),
        (size - 7, 8),
        (size - 6, 8),
        (size - 5, 8),
        (size - 4, 8),
        (size - 3, 8),
        (size - 2, 8),
        (size - 1, 8),
    ]
}

/// Writes both 15-bit format information copies into a module buffer of side `size`.
pub(crate) fn write_format_bits(size: usize, modules: &mut [bool], bits: u16) {
    let copies = [format_coords_primary(), format_coords_secondary(size)];
    for coords in copies {
        for (idx, (x, y)) in coords.into_iter().enumerate() {
            let dark = ((bits >> (14 - idx)) & 1) != 0;
            if let Some(slot) = modules.get_mut(y * size + x) {
                *slot = dark;
            }
        }
    }
}

fn ec_indicator(ec_level: EcLevel) -> u16 {
    match ec_level {
        EcLevel::L => 0b01,
        EcLevel::M => 0b00,
        EcLevel::Q => 0b11,
        EcLevel::H => 0b10,
    }
}

/// Computes the 15-bit masked BCH format word for `(ec_level, mask)`.
pub(crate) fn format_bits(ec_level: EcLevel, mask: u8) -> u16 {
    let data = (ec_indicator(ec_level) << 3) | u16::from(mask & 7);
    let mut rem = data << 10;
    for bit in (0..5).rev() {
        if (rem & (1 << (bit + 10))) != 0 {
            rem ^= FORMAT_GEN << bit;
        }
    }
    ((data << 10) | rem) ^ FORMAT_MASK
}

/// Computes the 18-bit BCH version word for versions 7 through 40, or `None` below version 7.
pub(crate) fn version_bits(version: u8) -> Option<u32> {
    if !(FIRST_VERSION_INFO..=MAX_VERSION).contains(&version) {
        return None;
    }
    let data = u32::from(version);
    let mut rem = data << 12;
    for bit in (0..6).rev() {
        if (rem & (1 << (bit + 12))) != 0 {
            rem ^= VERSION_GEN << bit;
        }
    }
    Some((data << 12) | rem)
}

/// Maps a 2-bit format EC indicator back to [`EcLevel`].
#[allow(dead_code)] // Used by the grid decoder in `scan`.
pub(crate) fn ec_from_indicator(bits: u8) -> EcLevel {
    match bits & 0b11 {
        0b01 => EcLevel::L,
        0b00 => EcLevel::M,
        0b11 => EcLevel::Q,
        _ => EcLevel::H,
    }
}

/// Reports whether `version` sits inside the valid QR range `1..=40`.
#[allow(dead_code)] // Used by the grid decoder in `scan`.
pub(crate) fn is_valid_version(version: u8) -> bool {
    (MIN_VERSION..=MAX_VERSION).contains(&version)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Format and version words from ISO/IEC 18004 Annex C and Annex D.
    #[test]
    fn format_and_version_bch_vectors() {
        assert_eq!(format_bits(EcLevel::L, 0), 0x77C4);
        assert_eq!(format_bits(EcLevel::M, 0), 0x5412);
        assert_eq!(format_bits(EcLevel::Q, 0), 0x355F);
        assert_eq!(format_bits(EcLevel::H, 0), 0x1689);

        assert_eq!(version_bits(6), None);
        assert_eq!(version_bits(7), Some(0x07C94));
        assert_eq!(version_bits(8), Some(0x085BC));
        assert_eq!(version_bits(40), Some(0x28C69));
    }
}
