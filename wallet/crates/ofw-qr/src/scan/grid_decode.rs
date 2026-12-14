//! Decodes a sampled `size x size` QR module grid into its payload bytes (ISO/IEC 18004,
//! section 7.9 and section 8).

use crate::qr::format::{
    decode_format_bits, decode_version_bits, format_coords_primary, format_coords_secondary,
    is_valid_version,
};
use crate::qr::mask::mask_bit;
use crate::qr::matrix::{Matrix, Zigzag};
use crate::qr::tables::{block_layout, total_codewords, BlockLayout};
use crate::qr::EcLevel;

use super::parse::{self, DecodeOutcome};
use super::rs_decode;

#[cfg(test)]
#[path = "grid_decode_tests.rs"]
mod tests;

fn version_from_size(size: usize, len: usize) -> Option<u8> {
    if size < 21 || !(size - 17).is_multiple_of(4) || size.checked_mul(size)? != len {
        return None;
    }
    let version = u8::try_from((size - 17) / 4).ok()?;
    is_valid_version(version).then_some(version)
}

fn read_format_copies(size: usize, modules: &[bool]) -> Option<(EcLevel, u8)> {
    let read = |coords: [(usize, usize); 15]| -> u16 {
        let mut word = 0u16;
        for (x, y) in coords {
            let dark = modules.get(y * size + x).copied().unwrap_or(false);
            word = (word << 1) | u16::from(dark);
        }
        word
    };
    let copy1 = read(format_coords_primary());
    let copy2 = read(format_coords_secondary(size));
    decode_format_bits(copy1, copy2)
}

fn verify_version_info(size: usize, version: u8, modules: &[bool]) -> bool {
    if version < 7 {
        return true;
    }
    let mut top_right = 0u32;
    let mut bottom_left = 0u32;
    for i in 0..18usize {
        let row = i / 3;
        let col = size - 11 + (i % 3);
        if modules.get(row * size + col).copied().unwrap_or(false) {
            top_right |= 1 << i;
        }
        if modules.get(col * size + row).copied().unwrap_or(false) {
            bottom_left |= 1 << i;
        }
    }
    decode_version_bits(top_right, bottom_left) == Some(version)
}

fn extract_codewords(size: usize, version: u8, mask: u8, modules: &[bool]) -> Vec<u8> {
    let func = Matrix::new(version).functional;
    let total_bytes = total_codewords(version);
    let mut out = Vec::with_capacity(total_bytes);
    let mut current = 0u8;
    let mut bit_count = 0u8;
    for (x, y) in Zigzag::new(size) {
        let idx = y * size + x;
        if func.get(idx).copied().unwrap_or(true) {
            continue;
        }
        let bit = modules.get(idx).copied().unwrap_or(false) ^ mask_bit(mask, x, y);
        current = (current << 1) | u8::from(bit);
        bit_count += 1;
        if bit_count == 8 {
            out.push(current);
            current = 0;
            bit_count = 0;
            if out.len() == total_bytes {
                break;
            }
        }
    }
    out
}

fn deinterleave_blocks(raw: &[u8], layout: BlockLayout) -> Option<Vec<Vec<u8>>> {
    let total_blocks = layout.total_blocks();
    if raw.len() != layout.total_codewords() || total_blocks == 0 {
        return None;
    }
    let cap = layout.short_data_len + 1 + layout.ec_per_block;
    let mut blocks: Vec<Vec<u8>> = (0..total_blocks).map(|_| Vec::with_capacity(cap)).collect();
    let mut cursor = 0usize;
    for pos in 0..=layout.short_data_len {
        let start = if pos == layout.short_data_len {
            layout.short_blocks
        } else {
            0
        };
        for block in blocks.iter_mut().skip(start) {
            block.push(*raw.get(cursor)?);
            cursor += 1;
        }
    }
    for _ in 0..layout.ec_per_block {
        for block in &mut blocks {
            block.push(*raw.get(cursor)?);
            cursor += 1;
        }
    }
    Some(blocks)
}

fn correct_and_join(mut blocks: Vec<Vec<u8>>, layout: BlockLayout) -> Option<Vec<u8>> {
    let mut data = Vec::with_capacity(layout.data_codewords());
    for (idx, block) in blocks.iter_mut().enumerate() {
        if !rs_decode::correct(block, layout.ec_per_block) {
            return None;
        }
        let data_len = layout.short_data_len + usize::from(idx >= layout.short_blocks);
        data.extend_from_slice(block.get(..data_len)?);
    }
    Some(data)
}

/// Reports which grid orientations pass format and version BCH checks before full sampling.
#[derive(Clone, Copy)]
pub(crate) struct HeaderCheck {
    pub(crate) normal: bool,
    pub(crate) mirrored: bool,
}

impl HeaderCheck {
    pub(crate) fn any(self) -> bool {
        self.normal || self.mirrored
    }
}

fn read_format_word<F>(coords: [(usize, usize); 15], mirrored: bool, sample: &mut F) -> Option<u16>
where
    F: FnMut(usize, usize) -> Option<bool>,
{
    let mut word = 0u16;
    for (x, y) in coords {
        let dark = if mirrored {
            sample(y, x)?
        } else {
            sample(x, y)?
        };
        word = (word << 1) | u16::from(dark);
    }
    Some(word)
}

fn check_version_headers<F>(dim: usize, version: u8, mirrored: bool, sample: &mut F) -> Option<bool>
where
    F: FnMut(usize, usize) -> Option<bool>,
{
    if version < 7 {
        return Some(true);
    }
    let (mut top_right, mut bottom_left) = (0u32, 0u32);
    for i in 0..18usize {
        let (row, col) = (i / 3, dim - 11 + (i % 3));
        let tr = if mirrored {
            sample(row, col)?
        } else {
            sample(col, row)?
        };
        let bl = if mirrored {
            sample(col, row)?
        } else {
            sample(row, col)?
        };
        if tr {
            top_right |= 1 << i;
        }
        if bl {
            bottom_left |= 1 << i;
        }
    }
    Some(decode_version_bits(top_right, bottom_left) == Some(version))
}

fn check_orientation<F>(dim: usize, version: u8, mirrored: bool, sample: &mut F) -> Option<bool>
where
    F: FnMut(usize, usize) -> Option<bool>,
{
    let copy1 = read_format_word(format_coords_primary(), mirrored, sample)?;
    let copy2 = read_format_word(format_coords_secondary(dim), mirrored, sample)?;
    if decode_format_bits(copy1, copy2).is_none() {
        return Some(false);
    }
    check_version_headers(dim, version, mirrored, sample)
}

/// Samples only the 30 format modules (and 36 version modules for versions 7+) in both
/// orientations so failing transforms skip full-grid sampling.
pub(crate) fn check_headers<F>(dim: usize, version: u8, mut sample: F) -> Option<HeaderCheck>
where
    F: FnMut(usize, usize) -> Option<bool>,
{
    let normal = check_orientation(dim, version, false, &mut sample)?;
    let mirrored = check_orientation(dim, version, true, &mut sample)?;
    Some(HeaderCheck { normal, mirrored })
}

/// Decodes a `size x size` row-major boolean module grid (`true` = dark).
pub(crate) fn decode_grid(size: usize, modules: &[bool]) -> DecodeOutcome {
    let Some(version) = version_from_size(size, modules.len()) else {
        return DecodeOutcome::Failed;
    };
    let Some((ec_level, mask)) = read_format_copies(size, modules) else {
        return DecodeOutcome::Failed;
    };
    if !verify_version_info(size, version, modules) {
        return DecodeOutcome::Failed;
    }
    let raw = extract_codewords(size, version, mask, modules);
    let layout = block_layout(version, ec_level);
    let Some(blocks) = deinterleave_blocks(&raw, layout) else {
        return DecodeOutcome::Failed;
    };
    let Some(data) = correct_and_join(blocks, layout) else {
        return DecodeOutcome::Failed;
    };
    parse::parse_segments(&data, version)
}
