//! Unit tests for the QR module grid decoder.
//!
//! Reference matrices come from ISO/IEC 18004 Annex I (`qrcode-rust` `test_annex_i_qr`, commit
//! `6f45f7ed65a8be7bd8fd78f4d4a4db75cb0e0bac`) and ZXing `EncoderTestCase.testEncode` (commit
//! `f9e9b43b48aeccadda7be770bacba2a9e2d247ca`).

use super::*;
use crate::qr::format::{format_bits, write_format_bits};
use crate::qr::QrCode;

fn grid_from_qr(code: &QrCode) -> Vec<bool> {
    let s = code.size();
    let mut grid = Vec::with_capacity(s * s);
    for y in 0..s {
        for x in 0..s {
            grid.push(code.is_dark(x, y));
        }
    }
    grid
}

fn parse_ascii_grid(text: &str) -> (usize, Vec<bool>) {
    let rows: Vec<&str> = text.trim().lines().collect();
    let size = rows.len();
    let mut grid = Vec::with_capacity(size * size);
    for row in rows {
        for ch in row.chars() {
            if ch == '#' || ch == '1' {
                grid.push(true);
            } else if ch == '.' || ch == '0' {
                grid.push(false);
            }
        }
    }
    assert_eq!(grid.len(), size * size);
    (size, grid)
}

#[test]
fn round_trips_versions_and_ec_levels() {
    let versions = [1u8, 2, 6, 7, 10, 20, 27, 40];
    let payloads: &[&[u8]] = &[b"0123456", b"UR:1-4/AB", b"hi!"];
    for &min_v in &versions {
        for level in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H] {
            let payload = payloads[usize::from(min_v) % payloads.len()];
            let code = QrCode::encode(payload, level, min_v).unwrap();
            assert_eq!(code.version(), min_v);
            let grid = grid_from_qr(&code);
            assert_eq!(
                decode_grid(code.size(), &grid),
                DecodeOutcome::Payload(payload.to_vec()),
                "v{min_v}-{level:?}"
            );
        }
    }
}

#[test]
fn corrects_data_module_flips_up_to_limit_and_refuses_beyond() {
    let code = QrCode::encode(b"UR:CHECK", EcLevel::M, 1).unwrap();
    let max_errors = block_layout(1, EcLevel::M).ec_per_block / 2;
    assert_eq!(max_errors, 5);

    let base = grid_from_qr(&code);
    let func = Matrix::new(1).functional;
    let data_positions: Vec<(usize, usize)> = Zigzag::new(code.size())
        .filter(|&(x, y)| !func[y * code.size() + x])
        .collect();

    let mut ok_grid = base;
    for cw in 0..max_errors {
        let (x, y) = data_positions[cw * 8];
        ok_grid[y * code.size() + x] = !ok_grid[y * code.size() + x];
    }
    assert_eq!(
        decode_grid(code.size(), &ok_grid),
        DecodeOutcome::Payload(b"UR:CHECK".to_vec())
    );

    let mut bad_grid = ok_grid;
    let (x, y) = data_positions[max_errors * 8];
    bad_grid[y * code.size() + x] = !bad_grid[y * code.size() + x];
    assert_eq!(decode_grid(code.size(), &bad_grid), DecodeOutcome::Failed);
}

#[test]
fn tolerates_one_destroyed_format_copy_and_refuses_bad_version_info() {
    let code = QrCode::encode(b"UR:FORMAT-TEST", EcLevel::Q, 7).unwrap();
    let s = code.size();
    let mut damaged = grid_from_qr(&code);
    for (x, y) in format_coords_primary() {
        damaged[y * s + x] = false;
    }
    let sec = format_coords_secondary(s);
    for (x, y) in [sec[0], sec[5], sec[14]] {
        damaged[y * s + x] = !damaged[y * s + x];
    }
    assert_eq!(
        decode_grid(s, &damaged),
        DecodeOutcome::Payload(b"UR:FORMAT-TEST".to_vec())
    );

    let mut wrong_ver = grid_from_qr(&code);
    let v8_bits = crate::qr::format::version_bits(8).unwrap();
    for i in 0..18usize {
        let dark = ((v8_bits >> i) & 1) != 0;
        let row = i / 3;
        let col = s - 11 + (i % 3);
        wrong_ver[row * s + col] = dark;
        wrong_ver[col * s + row] = dark;
    }
    assert_eq!(decode_grid(s, &wrong_ver), DecodeOutcome::Failed);
}

#[test]
fn decodes_annex_i_and_zxing_reference_matrices() {
    let (s1, annex_i) = parse_ascii_grid(
        "\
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
#######.####.#..#.#..",
    );
    assert_eq!(
        decode_grid(s1, &annex_i),
        DecodeOutcome::Payload(b"01234567".to_vec())
    );

    let (s2, zxing) = parse_ascii_grid(
        "\
1 1 1 1 1 1 1 0 1 1 1 1 0 0 1 1 1 1 1 1 1
1 0 0 0 0 0 1 0 0 1 1 1 0 0 1 0 0 0 0 0 1
1 0 1 1 1 0 1 0 0 1 0 1 1 0 1 0 1 1 1 0 1
1 0 1 1 1 0 1 0 1 1 1 0 1 0 1 0 1 1 1 0 1
1 0 1 1 1 0 1 0 0 1 1 1 0 0 1 0 1 1 1 0 1
1 0 0 0 0 0 1 0 0 1 0 0 0 0 1 0 0 0 0 0 1
1 1 1 1 1 1 1 0 1 0 1 0 1 0 1 1 1 1 1 1 1
0 0 0 0 0 0 0 0 0 0 1 0 1 0 0 0 0 0 0 0 0
0 0 1 0 1 1 1 0 1 1 0 0 1 1 0 0 0 1 0 0 1
1 0 1 1 1 0 0 1 0 0 0 1 0 1 0 0 0 0 0 0 0
0 0 1 1 0 0 1 0 1 0 0 0 1 0 1 0 1 0 1 1 0
1 1 0 1 0 1 0 1 1 1 0 1 0 1 0 0 0 0 0 1 0
0 0 1 1 0 1 1 1 1 0 0 0 1 0 1 0 1 1 1 1 0
0 0 0 0 0 0 0 0 1 0 0 1 1 1 0 1 0 1 0 0 0
1 1 1 1 1 1 1 0 0 0 1 0 1 0 1 1 0 0 0 0 1
1 0 0 0 0 0 1 0 1 1 1 1 0 1 0 1 1 1 1 0 1
1 0 1 1 1 0 1 0 1 0 1 1 0 1 0 1 0 0 0 0 1
1 0 1 1 1 0 1 0 0 1 1 0 1 1 1 1 0 1 0 1 0
1 0 1 1 1 0 1 0 1 0 0 0 1 0 1 0 1 1 1 0 1
1 0 0 0 0 0 1 0 0 1 1 0 1 1 0 1 0 0 0 1 1
1 1 1 1 1 1 1 0 0 0 0 0 0 0 0 0 1 0 1 0 1",
    );
    assert_eq!(
        decode_grid(s2, &zxing),
        DecodeOutcome::Payload(b"ABCDEF".to_vec())
    );
}

#[test]
fn refuses_all_zero_data_grid() {
    let base = Matrix::new(1);
    let mut grid = base.modules.clone();
    for y in 0..base.size {
        for x in 0..base.size {
            let idx = y * base.size + x;
            if !base.functional[idx] && mask_bit(0, x, y) {
                grid[idx] = true;
            }
        }
    }
    write_format_bits(base.size, &mut grid, format_bits(EcLevel::M, 0));
    assert_eq!(decode_grid(base.size, &grid), DecodeOutcome::Empty);
}
