//! Reference matrix vectors for the QR encoder.
//!
//! Sources:
//! - ISO/IEC 18004 Annex I (`"01234567"` at version 1-M), cross-checked with kennytm/qrcode-rust
//!   `test_annex_i_qr` (commit `6f45f7ed65a8be7bd8fd78f4d4a4db75cb0e0bac`).
//! - ZXing `EncoderTestCase.testEncode` (`"ABCDEF"` at version 1-H, mask 0) and
//!   `testEncodeShiftjisNumeric` (`"0123"` at version 1-M, mask 0), commit
//!   `f9e9b43b48aeccadda7be770bacba2a9e2d247ca`.

use ofw_qr::qr::{EcLevel, QrCode};

fn render_ascii(code: &QrCode) -> String {
    let mut lines = Vec::with_capacity(code.size());
    for y in 0..code.size() {
        let row: String = (0..code.size())
            .map(|x| if code.is_dark(x, y) { '#' } else { '.' })
            .collect();
        lines.push(row);
    }
    lines.join("\n")
}

fn is_v1_functional(x: usize, y: usize) -> bool {
    (!(9..13).contains(&x) && y < 9) || (x < 9 && y >= 13) || x == 6 || y == 6
}

fn remask_v1_to_mask_2(code: &QrCode, target_format: u16) -> String {
    let size = code.size();
    let mut grid = vec![false; size * size];
    for y in 0..size {
        for x in 0..size {
            let mut dark = code.is_dark(x, y);
            if !is_v1_functional(x, y) {
                // Undo mask 0 (`(x + y) % 2 == 0`) and apply mask 2 (`x % 3 == 0`).
                if (x + y) % 2 == 0 {
                    dark = !dark;
                }
                if x % 3 == 0 {
                    dark = !dark;
                }
            }
            grid[y * size + x] = dark;
        }
    }
    let f1 = [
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
    ];
    let f2 = [
        (8, 20),
        (8, 19),
        (8, 18),
        (8, 17),
        (8, 16),
        (8, 15),
        (8, 14),
        (13, 8),
        (14, 8),
        (15, 8),
        (16, 8),
        (17, 8),
        (18, 8),
        (19, 8),
        (20, 8),
    ];
    for coords in [f1, f2] {
        for (i, (x, y)) in coords.into_iter().enumerate() {
            grid[y * size + x] = ((target_format >> (14 - i)) & 1) != 0;
        }
    }
    (0..size)
        .map(|y| {
            (0..size)
                .map(|x| if grid[y * size + x] { '#' } else { '.' })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn iso_annex_i_matrix_matches_exact_modules() {
    let code = QrCode::encode(b"01234567", EcLevel::M, 1).unwrap();
    assert_eq!(code.version(), 1);
    assert_eq!(code.ec_level(), EcLevel::M);
    assert_eq!(code.size(), 21);
    // ISO/IEC 18004:2015 section 7.8.3 gives mask 0 penalty 297 and mask 2 penalty 397.
    // The standard lets an encoder pick any mask, so this test re-masks to Annex I's mask 2
    // (format word 0x5E7C).
    assert_eq!(code.mask(), 0);
    let expected = "\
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
    assert_eq!(remask_v1_to_mask_2(&code, 0x5E7C), expected);
}

#[test]
fn zxing_abcdef_1h_mask_0_matches_exact_modules() {
    let code = QrCode::encode(b"ABCDEF", EcLevel::H, 1).unwrap();
    assert_eq!(code.version(), 1);
    assert_eq!(code.ec_level(), EcLevel::H);
    assert_eq!(code.mask(), 0);
    let expected = "\
#######.####..#######
#.....#..###..#.....#
#.###.#..#.##.#.###.#
#.###.#.###.#.#.###.#
#.###.#..###..#.###.#
#.....#..#....#.....#
#######.#.#.#.#######
..........#.#........
..#.###.##..##...#..#
#.###..#...#.#.......
..##..#.#...#.#.#.##.
##.#.#.###.#.#.....#.
..##.####...#.#.####.
........#..###.#.#...
#######...#.#.##....#
#.....#.####.#.####.#
#.###.#.#.##.#.#....#
#.###.#..##.####.#.#.
#.###.#.#...#.#.###.#
#.....#..##.##.#...##
#######.........#.#.#";
    assert_eq!(render_ascii(&code), expected);
}

#[test]
fn zxing_0123_1m_mask_0_matches_exact_modules() {
    let code = QrCode::encode(b"0123", EcLevel::M, 1).unwrap();
    assert_eq!(code.version(), 1);
    assert_eq!(code.mask(), 0);
    let expected = "\
#######.....#.#######
#.....#.##.#..#.....#
#.###.#..##...#.###.#
#.###.#...#...#.###.#
#.###.#.#.###.#.###.#
#.....#..#.#..#.....#
#######.#.#.#.#######
.........##..........
#.#.#.#.....#...#..#.
.......##.##.#.#.#.#.
.#.#.####..#.###.#.#.
.###......####.###.#.
...#########.###..#.#
........##....#...##.
#######..#..#...#...#
#.....#..#....#...#..
#.###.#.##..#.#.#.#.#
#.###.#..###.#.#.#.#.
#.###.#.#.##.###.##.#
#.....#...####.###...
#######.#.##.###.##.#";
    assert_eq!(render_ascii(&code), expected);
}
