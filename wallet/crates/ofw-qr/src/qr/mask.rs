//! Data mask application and ISO/IEC 18004 section 7.8.3 penalty evaluation.

use super::format::{format_bits, write_format_bits};
use super::matrix::Matrix;
use super::EcLevel;

const MASK_COUNT: u8 = 8;
const PENALTY_N1: u32 = 3;
const PENALTY_N2: u32 = 3;
const PENALTY_N3: u32 = 40;
const PENALTY_N4: u32 = 10;

const FINDER_CORE: [bool; 7] = [true, false, true, true, true, false, true];
const QUIET_LIGHT_RUN: usize = 4;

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

fn is_light_range(line: &[bool], start: isize, end: isize) -> bool {
    let lo = start.max(0) as usize;
    let hi = (end.max(0) as usize).min(line.len());
    // ISO/IEC 18004 treats the quiet zone outside the symbol as light, matching Nayuki's
    // generator and qrcode-rust. Pinned ZXing revision f9e9b43 differs at symbol edges.
    line.get(lo..hi).is_none_or(|slice| !slice.contains(&true))
}

fn rule_3_line(line: &[bool]) -> u32 {
    let core_len = FINDER_CORE.len();
    if line.len() < core_len {
        return 0;
    }
    let mut score = 0u32;
    for i in 0..=(line.len() - core_len) {
        if line.get(i..i + core_len) != Some(FINDER_CORE.as_slice()) {
            continue;
        }
        let pos = i as isize;
        let left = is_light_range(line, pos - QUIET_LIGHT_RUN as isize, pos);
        let right = is_light_range(
            line,
            pos + core_len as isize,
            pos + (core_len + QUIET_LIGHT_RUN) as isize,
        );
        if left || right {
            score += PENALTY_N3;
        }
    }
    score
}

fn penalty_rule_3(size: usize, modules: &[bool]) -> u32 {
    if size < FINDER_CORE.len() {
        return 0;
    }
    let mut score = 0u32;
    let mut col_buf = vec![false; size];
    for y in 0..size {
        let row = modules.get(y * size..(y + 1) * size).unwrap_or(&[]);
        score += rule_3_line(row);
    }
    for x in 0..size {
        for (y, slot) in col_buf.iter_mut().enumerate() {
            *slot = modules.get(y * size + x).copied().unwrap_or(false);
        }
        score += rule_3_line(&col_buf);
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

    // Under ISO/IEC 18004:2015 section 7.8.3 with light quiet-zone rule 3, mask 2 scores 1,037
    // versus mask 0's 1,057, so "01234567" at 1-M reproduces Annex I directly.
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
            (155, 102, 800, 0)
        );
        assert_eq!(
            (
                penalty_rule_1(21, &m2),
                penalty_rule_2(21, &m2),
                penalty_rule_3(21, &m2),
                penalty_rule_4(&m2)
            ),
            (206, 111, 720, 0)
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

    #[test]
    fn rule_3_counts_quiet_zone_at_edges_and_double_sided_core_once() {
        let size = 15usize;
        let core = [true, false, true, true, true, false, true];

        // Left-edge core followed by dark modules relies on the light quiet zone to the left.
        let mut left_edge = vec![false; size * size];
        left_edge[..7].copy_from_slice(&core);
        left_edge[7] = true;
        assert_eq!(penalty_rule_3(size, &left_edge), PENALTY_N3);

        // Right-edge core preceded by dark modules relies on the light quiet zone to the right.
        let mut right_edge = vec![false; size * size];
        right_edge[size - 7..size].copy_from_slice(&core);
        right_edge[size - 8] = true;
        assert_eq!(penalty_rule_3(size, &right_edge), PENALTY_N3);

        // Top-edge vertical core followed by a dark module relies on the top quiet zone.
        let mut top_edge = vec![false; size * size];
        for (y, &dark) in core.iter().enumerate() {
            top_edge[y * size] = dark;
        }
        top_edge[7 * size] = true;
        assert_eq!(penalty_rule_3(size, &top_edge), PENALTY_N3);

        // Interior core bordered by 4 light modules on both sides counts once, matching ZXing.
        let mut both_sides = vec![false; size * size];
        both_sides[4..11].copy_from_slice(&core);
        assert_eq!(penalty_rule_3(size, &both_sides), PENALTY_N3);
    }
}
