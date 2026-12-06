//! QR matrix functional patterns and zigzag data placement (ISO/IEC 18004, section 7.7).

use super::format::{format_coords_primary, format_coords_secondary, version_bits};
use super::tables::{alignment_coords, symbol_size};

/// Holds the unmasked QR modules and marks which modules belong to functional patterns.
pub(crate) struct Matrix {
    pub(crate) size: usize,
    pub(crate) modules: Vec<bool>,
    pub(crate) functional: Vec<bool>,
}

impl Matrix {
    /// Builds a matrix with every functional pattern placed for `version`.
    pub(crate) fn new(version: u8) -> Self {
        let size = symbol_size(version);
        let mut matrix = Self {
            size,
            modules: vec![false; size * size],
            functional: vec![false; size * size],
        };
        matrix.place_finders();
        matrix.place_alignments(version);
        matrix.place_timing();
        matrix.place_dark_and_format_slots();
        matrix.place_version_info(version);
        matrix
    }

    fn set_func(&mut self, x: usize, y: usize, dark: bool) {
        if x < self.size && y < self.size {
            let idx = y * self.size + x;
            if let Some(slot) = self.modules.get_mut(idx) {
                *slot = dark;
            }
            if let Some(slot) = self.functional.get_mut(idx) {
                *slot = true;
            }
        }
    }

    fn is_func(&self, x: usize, y: usize) -> bool {
        if x >= self.size || y >= self.size {
            return true;
        }
        self.functional
            .get(y * self.size + x)
            .copied()
            .unwrap_or(true)
    }

    fn place_finder(&mut self, origin_x: usize, origin_y: usize) {
        for dy in -1isize..=7 {
            for dx in -1isize..=7 {
                let x = origin_x as isize + dx;
                let y = origin_y as isize + dy;
                if x < 0 || y < 0 || x >= self.size as isize || y >= self.size as isize {
                    continue;
                }
                let dist = (dx - 3).abs().max((dy - 3).abs());
                let dark = dist != 2 && dist != 4;
                self.set_func(x as usize, y as usize, dark);
            }
        }
    }

    fn place_finders(&mut self) {
        let far = self.size - 7;
        self.place_finder(0, 0);
        self.place_finder(far, 0);
        self.place_finder(0, far);
    }

    fn place_alignments(&mut self, version: u8) {
        let coords = alignment_coords(version);
        for &cy in coords {
            for &cx in coords {
                if self.is_func(cx, cy) {
                    continue;
                }
                for dy in -2isize..=2 {
                    for dx in -2isize..=2 {
                        let dark = dx.abs().max(dy.abs()) != 1;
                        self.set_func(
                            (cx as isize + dx) as usize,
                            (cy as isize + dy) as usize,
                            dark,
                        );
                    }
                }
            }
        }
    }

    fn place_timing(&mut self) {
        for pos in 8..self.size - 8 {
            let dark = pos % 2 == 0;
            self.set_func(pos, 6, dark);
            self.set_func(6, pos, dark);
        }
    }

    fn place_dark_and_format_slots(&mut self) {
        self.set_func(8, self.size - 8, true);
        for (x, y) in format_coords_primary() {
            self.set_func(x, y, false);
        }
        for (x, y) in format_coords_secondary(self.size) {
            self.set_func(x, y, false);
        }
    }

    fn place_version_info(&mut self, version: u8) {
        let Some(bits) = version_bits(version) else {
            return;
        };
        for i in 0..18usize {
            let dark = ((bits >> i) & 1) != 0;
            let row = i / 3;
            let col = self.size - 11 + (i % 3);
            self.set_func(col, row, dark);
            self.set_func(row, col, dark);
        }
    }

    /// Writes interleaved data and error-correction bytes into non-functional modules in zigzag
    /// order.
    pub(crate) fn place_codewords(&mut self, codewords: &[u8]) {
        let total_bits = codewords.len() * 8;
        let mut bit_idx = 0usize;
        for (x, y) in Zigzag::new(self.size) {
            if self.is_func(x, y) {
                continue;
            }
            let dark = if bit_idx < total_bits {
                let byte = codewords.get(bit_idx / 8).copied().unwrap_or(0);
                ((byte >> (7 - (bit_idx % 8))) & 1) != 0
            } else {
                false
            };
            if let Some(slot) = self.modules.get_mut(y * self.size + x) {
                *slot = dark;
            }
            bit_idx += 1;
        }
    }
}

/// Walks a `size x size` QR symbol in the ISO/IEC 18004 two-column zigzag order, skipping column 6.
pub(crate) struct Zigzag {
    size: usize,
    right_col: usize,
    row: usize,
    going_up: bool,
    left_step: bool,
    done: bool,
}

impl Zigzag {
    pub(crate) fn new(size: usize) -> Self {
        Self {
            size,
            right_col: size.saturating_sub(1),
            row: size.saturating_sub(1),
            going_up: true,
            left_step: false,
            done: size < 2,
        }
    }

    fn advance_strip(&mut self) {
        if self.right_col <= 1 {
            self.done = true;
            return;
        }
        self.right_col -= 2;
        // Skip the vertical timing pattern in column 6.
        if self.right_col == 6 {
            self.right_col = 5;
        }
        self.going_up = !self.going_up;
    }
}

impl Iterator for Zigzag {
    type Item = (usize, usize);

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let col = if self.left_step {
            self.right_col - 1
        } else {
            self.right_col
        };
        let pos = (col, self.row);
        if !self.left_step {
            self.left_step = true;
        } else {
            self.left_step = false;
            if self.going_up {
                if self.row > 0 {
                    self.row -= 1;
                } else {
                    self.advance_strip();
                }
            } else if self.row + 1 < self.size {
                self.row += 1;
            } else {
                self.advance_strip();
            }
        }
        Some(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::tables::{total_codewords, MAX_VERSION, MIN_VERSION};

    // Checks version 7's version-info module placement against `qrcode-rust`
    // `canvas::tests::test_draw_version_info_7` (commit 6f45f7ed65a8be7bd8fd78f4d4a4db75cb0e0bac).
    #[test]
    fn version_7_info_placement_matches_qrcode_rust() {
        let m = Matrix::new(7);
        let tr_expected = ["..#", ".#.", ".#.", ".##", "###", "..."];
        for (y, row) in tr_expected.iter().enumerate() {
            for (dx, ch) in row.chars().enumerate() {
                let x = 34 + dx;
                assert_eq!(m.modules[y * m.size + x], ch == '#', "TR ({x}, {y})");
            }
        }
        let bl_expected = ["....#.", ".####.", "#..##."];
        for (dy, row) in bl_expected.iter().enumerate() {
            let y = 34 + dy;
            for (x, ch) in row.chars().enumerate() {
                assert_eq!(m.modules[y * m.size + x], ch == '#', "BL ({x}, {y})");
            }
        }
    }

    #[test]
    fn non_functional_module_count_matches_table_for_all_versions() {
        for v in MIN_VERSION..=MAX_VERSION {
            let m = Matrix::new(v);
            let data_mods = m.functional.iter().filter(|&&f| !f).count();
            assert_eq!(data_mods / 8, total_codewords(v), "version {v}");
            assert!(data_mods % 8 <= 7);
        }
    }
}
