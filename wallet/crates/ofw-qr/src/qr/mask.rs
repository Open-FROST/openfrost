//! Data mask application and ISO/IEC 18004 section 7.8.3 penalty evaluation.

use super::format::{format_bits, write_format_bits};
use super::matrix::Matrix;
use super::EcLevel;

const MASK_COUNT: u8 = 8;
const PENALTY_N1: u32 = 3;
const PENALTY_N2: u32 = 3;
const PENALTY_N3: u32 = 40;
const PENALTY_N4: u32 = 10;

const FINDER_TAIL: [bool; 11] = [
    true, false, true, true, true, false, true, false, false, false, false,
];
const FINDER_HEAD: [bool; 11] = [
    false, false, false, false, true, false, true, true, true, false, true,
];

/// Evaluates the ISO/IEC 18004 Table 10 mask condition for `mask` (`0..=7`) at `(x, y)`.
pub(crate) fn mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (y + x).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (y + x).is_multiple_of(3),
        4 => ((y / 2) + (x / 3)).is_multiple_of(2),
        5 => ((y * x) % 2) + ((y * x) % 3) == 0,
        6 => (((y * x) % 2) + ((y * x) % 3)).is_multiple_of(2),
        _ => (((y + x) % 2) + ((y * x) % 3)).is_multiple_of(2),
    }
}

fn apply_mask(base: &Matrix, ec_level: EcLevel, mask: u8) -> Vec<bool> {
    let size = base.size;
    let mut out = base.modules.clone();
    for y in 0..size {
        for x in 0..size {
            let idx = y * size + x;
            if !base.functional.get(idx).copied().unwrap_or(true) && mask_bit(mask, x, y) {
                if let Some(slot) = out.get_mut(idx) {
                    *slot = !*slot;
                }
            }
        }
    }
    write_format_bits(size, &mut out, format_bits(ec_level, mask));
    out
}

fn run_penalty_line(iter: impl Iterator<Item = bool>) -> u32 {
    let mut score = 0u32;
    let mut prev: Option<bool> = None;
    let mut run = 0u32;
    for dark in iter {
        if prev == Some(dark) {
            run += 1;
        } else {
            if run >= 5 {
                score += PENALTY_N1 + (run - 5);
            }
            prev = Some(dark);
            run = 1;
        }
    }
    if run >= 5 {
        score += PENALTY_N1 + (run - 5);
    }
    score
}

fn penalty_rule_1(size: usize, modules: &[bool]) -> u32 {
    let mut score = 0u32;
    for y in 0..size {
        score += run_penalty_line(
            (0..size).map(|x| modules.get(y * size + x).copied().unwrap_or(false)),
        );
    }
    for x in 0..size {
        score += run_penalty_line(
            (0..size).map(|y| modules.get(y * size + x).copied().unwrap_or(false)),
        );
    }
    score
}

fn penalty_rule_2(size: usize, modules: &[bool]) -> u32 {
    let mut score = 0u32;
    for y in 0..size.saturating_sub(1) {
        for x in 0..size.saturating_sub(1) {
            let tl = modules.get(y * size + x).copied().unwrap_or(false);
            let tr = modules.get(y * size + x + 1).copied().unwrap_or(false);
            let bl = modules.get((y + 1) * size + x).copied().unwrap_or(false);
            let br = modules
                .get((y + 1) * size + x + 1)
                .copied()
                .unwrap_or(false);
            if tl == tr && tl == bl && tl == br {
                score += PENALTY_N2;
            }
        }
    }
    score
}

fn matches_finder_window(line: &[bool]) -> bool {
    line == FINDER_TAIL || line == FINDER_HEAD
}

fn penalty_rule_3(size: usize, modules: &[bool]) -> u32 {
    if size < 11 {
        return 0;
    }
    let mut score = 0u32;
    let mut col_buf = vec![false; size];
    for y in 0..size {
        let row = modules.get(y * size..(y + 1) * size).unwrap_or(&[]);
        for win in row.windows(11) {
            if matches_finder_window(win) {
                score += PENALTY_N3;
            }
        }
    }
    for x in 0..size {
        for (y, slot) in col_buf.iter_mut().enumerate() {
            *slot = modules.get(y * size + x).copied().unwrap_or(false);
        }
        for win in col_buf.windows(11) {
            if matches_finder_window(win) {
                score += PENALTY_N3;
            }
        }
    }
    score
}

fn penalty_rule_4(modules: &[bool]) -> u32 {
    let total = modules.len();
    if total == 0 {
        return 0;
    }
    let dark = modules.iter().filter(|&&m| m).count();
    let steps = (dark * 20).abs_diff(total * 10) / total;
    (steps as u32) * PENALTY_N4
}

fn total_penalty(size: usize, modules: &[bool]) -> u32 {
    penalty_rule_1(size, modules)
        + penalty_rule_2(size, modules)
        + penalty_rule_3(size, modules)
        + penalty_rule_4(modules)
}

/// Evaluates all eight masks and returns the `(mask, modules)` with the lowest penalty. Ties go to
/// the lower mask index.
pub(crate) fn pick_best_mask(base: &Matrix, ec_level: EcLevel) -> (u8, Vec<bool>) {
    let mut best_mask = 0u8;
    let mut best_modules = apply_mask(base, ec_level, 0);
    let mut best_score = total_penalty(base.size, &best_modules);
    for mask in 1..MASK_COUNT {
        let candidate = apply_mask(base, ec_level, mask);
        let score = total_penalty(base.size, &candidate);
        if score < best_score {
            best_score = score;
            best_mask = mask;
            best_modules = candidate;
        }
    }
    (best_mask, best_modules)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::{bits, interleave, tables};

    fn render_ascii(size: usize, modules: &[bool]) -> String {
        (0..size)
            .map(|y| {
                (0..size)
                    .map(|x| if modules[y * size + x] { '#' } else { '.' })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ISO/IEC 18004 Annex I ("01234567", 1-M) was drawn with mask 2 under the 2000 edition's Rule
    // 3 (which omitted the 4-module light quiet check). Under ISO/IEC 18004:2015 section 7.8.3,
    // mask 0 scores 297 versus mask 2's 397; applying mask 2 directly reproduces Annex I exactly.
    #[test]
    fn annex_i_mask_2_exact_and_2015_penalty_breakdown() {
        let data = bits::encode_data_codewords(b"01234567", 1, EcLevel::M, bits::Mode::Numeric);
        let codewords = interleave::interleave(&data, tables::block_layout(1, EcLevel::M));
        let mut base = Matrix::new(1);
        base.place_codewords(&codewords);

        let m0 = apply_mask(&base, EcLevel::M, 0);
        let m2 = apply_mask(&base, EcLevel::M, 2);
        assert_eq!(
            (
                penalty_rule_1(21, &m0),
                penalty_rule_2(21, &m0),
                penalty_rule_3(21, &m0),
                penalty_rule_4(&m0)
            ),
            (155, 102, 40, 0)
        );
        assert_eq!(
            (
                penalty_rule_1(21, &m2),
                penalty_rule_2(21, &m2),
                penalty_rule_3(21, &m2),
                penalty_rule_4(&m2)
            ),
            (206, 111, 80, 0)
        );
        let expected_annex_i = "\
#######..#.##.#######
#.....#..####.#.....#
#.###.#.#.....#.###.#
#.###.#.##....#.###.#
#.###.#.#.###.#.###.#
#.....#.#...#.#.....#
#######.#.#.#.#######
........#..##........
#.#####..#..#.#####..
...#.#.##.#.#..#.##..
..#...##.#.#.#..#####
....#....#.....####..
...######..#.#..#....
........#.#####..##..
#######..##.#.##.....
#.....#.#.#####...#.#
#.###.#.#...#..#.##..
#.###.#.##..#..#.....
#.###.#.#.##.#..#.#..
#.....#........##.##.
#######.####.#..#.#..";
        assert_eq!(render_ascii(21, &m2), expected_annex_i);
    }
}
