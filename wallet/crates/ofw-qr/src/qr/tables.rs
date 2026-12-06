//! Per-version QR Code tables from ISO/IEC 18004:2015 Table 9 (error correction characteristics)
//! and Annex E Table E.1 (alignment pattern centre coordinates).

use super::EcLevel;

pub(crate) const MIN_VERSION: u8 = 1;
pub(crate) const MAX_VERSION: u8 = 40;

const FINDER_AND_SEP_MODULES: usize = 3 * 8 * 8;
const FORMAT_AND_DARK_MODULES: usize = 31;
const VERSION_INFO_MODULES: usize = 36;

/// Alignment pattern centre coordinates for versions 1 to 40 (ISO/IEC 18004:2015, Annex E,
/// Table E.1).
const ALIGNMENT_COORDS: [&[usize]; 40] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
    &[6, 30, 54],
    &[6, 32, 58],
    &[6, 34, 62],
    &[6, 26, 46, 66],
    &[6, 26, 48, 70],
    &[6, 26, 50, 74],
    &[6, 30, 54, 78],
    &[6, 30, 56, 82],
    &[6, 30, 58, 86],
    &[6, 34, 62, 90],
    &[6, 28, 50, 72, 94],
    &[6, 26, 50, 74, 98],
    &[6, 30, 54, 78, 102],
    &[6, 28, 54, 80, 106],
    &[6, 32, 58, 84, 110],
    &[6, 30, 58, 86, 114],
    &[6, 34, 62, 90, 118],
    &[6, 26, 50, 74, 98, 122],
    &[6, 30, 54, 78, 102, 126],
    &[6, 26, 52, 78, 104, 130],
    &[6, 30, 56, 82, 108, 134],
    &[6, 34, 60, 86, 112, 138],
    &[6, 30, 58, 86, 114, 142],
    &[6, 34, 62, 90, 118, 146],
    &[6, 30, 54, 78, 102, 126, 150],
    &[6, 24, 50, 76, 102, 128, 154],
    &[6, 28, 54, 80, 106, 132, 158],
    &[6, 32, 58, 84, 110, 136, 162],
    &[6, 26, 54, 82, 110, 138, 166],
    &[6, 30, 58, 86, 114, 142, 170],
];

/// Pairs `(ec_codewords_per_block, total_blocks)` for versions 1 to 40 across `[L, M, Q, H]`
/// (ISO/IEC 18004:2015, Table 9).
const EC_SPEC: [[(u8, u8); 4]; 40] = [
    [(7, 1), (10, 1), (13, 1), (17, 1)],      // v1
    [(10, 1), (16, 1), (22, 1), (28, 1)],     // v2
    [(15, 1), (26, 1), (18, 2), (22, 2)],     // v3
    [(20, 1), (18, 2), (26, 2), (16, 4)],     // v4
    [(26, 1), (24, 2), (18, 4), (22, 4)],     // v5
    [(18, 2), (16, 4), (24, 4), (28, 4)],     // v6
    [(20, 2), (18, 4), (18, 6), (26, 5)],     // v7
    [(24, 2), (22, 4), (22, 6), (26, 6)],     // v8
    [(30, 2), (22, 5), (20, 8), (24, 8)],     // v9
    [(18, 4), (26, 5), (24, 8), (28, 8)],     // v10
    [(20, 4), (30, 5), (28, 8), (24, 11)],    // v11
    [(24, 4), (22, 8), (26, 10), (28, 11)],   // v12
    [(26, 4), (22, 9), (24, 12), (22, 16)],   // v13
    [(30, 4), (24, 9), (20, 16), (24, 16)],   // v14
    [(22, 6), (24, 10), (30, 12), (24, 18)],  // v15
    [(24, 6), (28, 10), (24, 17), (30, 16)],  // v16
    [(28, 6), (28, 11), (28, 16), (28, 19)],  // v17
    [(30, 6), (26, 13), (28, 18), (28, 21)],  // v18
    [(28, 7), (26, 14), (26, 21), (26, 25)],  // v19
    [(28, 8), (26, 16), (30, 20), (28, 25)],  // v20
    [(28, 8), (26, 17), (28, 23), (30, 25)],  // v21
    [(28, 9), (28, 17), (30, 23), (24, 34)],  // v22
    [(30, 9), (28, 18), (30, 25), (30, 30)],  // v23
    [(30, 10), (28, 20), (30, 27), (30, 32)], // v24
    [(26, 12), (28, 21), (30, 29), (30, 35)], // v25
    [(28, 12), (28, 23), (28, 34), (30, 37)], // v26
    [(30, 12), (28, 25), (30, 34), (30, 40)], // v27
    [(30, 13), (28, 26), (30, 35), (30, 42)], // v28
    [(30, 14), (28, 28), (30, 38), (30, 45)], // v29
    [(30, 15), (28, 29), (30, 40), (30, 48)], // v30
    [(30, 16), (28, 31), (30, 43), (30, 51)], // v31
    [(30, 17), (28, 33), (30, 45), (30, 54)], // v32
    [(30, 18), (28, 35), (30, 48), (30, 57)], // v33
    [(30, 19), (28, 37), (30, 51), (30, 60)], // v34
    [(30, 19), (28, 38), (30, 53), (30, 63)], // v35
    [(30, 20), (28, 40), (30, 56), (30, 66)], // v36
    [(30, 21), (28, 43), (30, 59), (30, 70)], // v37
    [(30, 22), (28, 45), (30, 62), (30, 74)], // v38
    [(30, 24), (28, 47), (30, 65), (30, 77)], // v39
    [(30, 25), (28, 49), (30, 68), (30, 81)], // v40
];

/// Describes how data and parity bytes split across Reed-Solomon blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlockLayout {
    pub(crate) ec_per_block: usize,
    pub(crate) short_blocks: usize,
    pub(crate) short_data_len: usize,
    pub(crate) long_blocks: usize,
}

impl BlockLayout {
    pub(crate) fn total_blocks(self) -> usize {
        self.short_blocks + self.long_blocks
    }

    pub(crate) fn data_codewords(self) -> usize {
        self.short_blocks * self.short_data_len + self.long_blocks * (self.short_data_len + 1)
    }

    pub(crate) fn total_codewords(self) -> usize {
        self.data_codewords() + self.total_blocks() * self.ec_per_block
    }
}

pub(crate) fn symbol_size(version: u8) -> usize {
    17 + 4 * usize::from(version)
}

pub(crate) fn alignment_coords(version: u8) -> &'static [usize] {
    version
        .checked_sub(1)
        .and_then(|idx| ALIGNMENT_COORDS.get(usize::from(idx)))
        .copied()
        .unwrap_or(&[])
}

/// Counts total data-plus-EC bytes available in `version` from its functional pattern geometry.
pub(crate) fn total_codewords(version: u8) -> usize {
    if !(MIN_VERSION..=MAX_VERSION).contains(&version) {
        return 0;
    }
    let size = symbol_size(version);
    let align_count = alignment_coords(version).len();
    // Three corners of the alignment grid overlap finder patterns; intermediate alignments along
    // row 6 and column 6 overlap timing patterns by 5 modules each.
    let align_modules = if align_count >= 2 {
        25 * (align_count * align_count - 3) - 10 * (align_count - 2)
    } else {
        0
    };
    let timing_modules = 2 * (size - 16);
    let version_modules = if version >= 7 {
        VERSION_INFO_MODULES
    } else {
        0
    };
    let functional = FINDER_AND_SEP_MODULES
        + timing_modules
        + FORMAT_AND_DARK_MODULES
        + version_modules
        + align_modules;
    (size * size - functional) / 8
}

fn ec_spec(version: u8, ec_level: EcLevel) -> Option<(usize, usize)> {
    let level_idx = match ec_level {
        EcLevel::L => 0,
        EcLevel::M => 1,
        EcLevel::Q => 2,
        EcLevel::H => 3,
    };
    let (ec_raw, blocks_raw) = version
        .checked_sub(1)
        .and_then(|idx| EC_SPEC.get(usize::from(idx)))
        .and_then(|row| row.get(level_idx))
        .copied()?;
    Some((usize::from(ec_raw), usize::from(blocks_raw)))
}

/// Returns the block split for `(version, ec_level)`.
pub(crate) fn block_layout(version: u8, ec_level: EcLevel) -> BlockLayout {
    let Some((ec_per_block, total_blocks)) = ec_spec(version, ec_level) else {
        return BlockLayout {
            ec_per_block: 0,
            short_blocks: 0,
            short_data_len: 0,
            long_blocks: 0,
        };
    };
    let data = total_codewords(version).saturating_sub(ec_per_block * total_blocks);
    let short_data_len = data / total_blocks;
    let long_blocks = data % total_blocks;
    BlockLayout {
        ec_per_block,
        short_blocks: total_blocks - long_blocks,
        short_data_len,
        long_blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Checks block layouts against ZXing's
    // `EncoderTestCase.testGetNumDataBytesAndNumECBytesForBlockID`
    // (commit f9e9b43b48aeccadda7be770bacba2a9e2d247ca).
    #[test]
    fn zxing_block_layout_vectors() {
        let check = |v, lvl, expected| {
            let lay = block_layout(v, lvl);
            let actual = (
                lay.total_codewords(),
                lay.data_codewords(),
                lay.ec_per_block,
                lay.short_blocks,
                lay.short_data_len,
                lay.long_blocks,
            );
            assert_eq!(actual, expected);
        };
        check(1, EcLevel::H, (26, 9, 17, 1, 9, 0));
        check(3, EcLevel::H, (70, 26, 22, 2, 13, 0));
        check(7, EcLevel::H, (196, 66, 26, 4, 13, 1));
        check(40, EcLevel::H, (3706, 1276, 30, 20, 15, 61));
    }

    #[test]
    fn all_versions_match_geometric_capacity_and_monotonicity() {
        let mut prev_data = [0usize; 4];
        for v in MIN_VERSION..=MAX_VERSION {
            let s = symbol_size(v);
            let align = alignment_coords(v);
            if v == 1 {
                assert!(align.is_empty());
            } else {
                assert_eq!(align.first().copied(), Some(6));
                assert_eq!(align.last().copied(), Some(s - 7));
            }
            let total = total_codewords(v);
            for (idx, level) in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H]
                .into_iter()
                .enumerate()
            {
                let lay = block_layout(v, level);
                assert_eq!(lay.total_codewords(), total, "v{v}-{level:?}");
                assert!(
                    lay.short_data_len + lay.ec_per_block <= 255,
                    "v{v}-{level:?}"
                );
                assert!(lay.data_codewords() > prev_data[idx], "v{v}-{level:?}");
                prev_data[idx] = lay.data_codewords();
            }
        }
    }
}
