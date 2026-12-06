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

fn mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => ((y / 2) + (x / 3)).is_multiple_of(2),
        5 => ((x * y) % 2) + ((x * y) % 3) == 0,
        6 => (((x * y) % 2) + ((x * y) % 3)).is_multiple_of(2),
        _ => (((x + y) % 2) + ((x * y) % 3)).is_multiple_of(2),
    }
}

const V1_FORMAT_PRIMARY: [(usize, usize); 15] = [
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

const V1_FORMAT_SECONDARY: [(usize, usize); 15] = [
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

fn read_format_word(code: &QrCode, coords: &[(usize, usize); 15]) -> u16 {
    let mut word = 0u16;
    for &(x, y) in coords {
        word = (word << 1) | u16::from(code.is_dark(x, y));
    }
    word
}

fn assert_v1_format_copies(code: &QrCode, expected_word: u16) {
    assert_eq!(
        read_format_word(code, &V1_FORMAT_PRIMARY),
        expected_word,
        "primary format copy mismatch"
    );
    assert_eq!(
        read_format_word(code, &V1_FORMAT_SECONDARY),
        expected_word,
        "secondary format copy mismatch"
    );
}

fn remask_v1(code: &QrCode, target_mask: u8, target_format: u16) -> String {
    let size = code.size();
    let src_mask = code.mask();
    let mut grid = vec![false; size * size];
    for y in 0..size {
        for x in 0..size {
            let mut dark = code.is_dark(x, y);
            if !is_v1_functional(x, y) && mask_bit(src_mask, x, y) != mask_bit(target_mask, x, y) {
                dark = !dark;
            }
            grid[y * size + x] = dark;
        }
    }
    for coords in [V1_FORMAT_PRIMARY, V1_FORMAT_SECONDARY] {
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
    // Under ISO/IEC 18004:2015 section 7.8.3 with light quiet-zone rule 3, mask 2 scores 1,037
    // and mask 0 scores 1,057, so QrCode::encode selects Annex I's mask 2 directly.
    assert_eq!(code.mask(), 2);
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
    assert_eq!(render_ascii(&code), expected);
}

#[test]
fn zxing_abcdef_1h_mask_0_matches_exact_modules() {
    let code = QrCode::encode(b"ABCDEF", EcLevel::H, 1).unwrap();
    assert_eq!(code.version(), 1);
    assert_eq!(code.ec_level(), EcLevel::H);
    // With light quiet-zone rule 3, mask 4 scores 1,055 vs mask 0's 1,110 (ZXing commit f9e9b43
    // returns false for out-of-bounds rule-3 slices and picks mask 0). Verify both Annex C format
    // copies for H/mask 4 (0x0762) before re-masking data modules to mask 0 (0x1689).
    assert_eq!(code.mask(), 4);
    assert_v1_format_copies(&code, 0x0762);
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
    assert_eq!(remask_v1(&code, 0, 0x1689), expected);
}

#[test]
fn zxing_0123_1m_mask_0_matches_exact_modules() {
    let code = QrCode::encode(b"0123", EcLevel::M, 1).unwrap();
    assert_eq!(code.version(), 1);
    assert_eq!(code.ec_level(), EcLevel::M);
    // With light quiet-zone rule 3, mask 2 scores 1,000 vs mask 0's 1,034. Verify both Annex C
    // format copies for M/mask 2 (0x5E7C) before re-masking data modules to mask 0 (0x5412).
    assert_eq!(code.mask(), 2);
    assert_v1_format_copies(&code, 0x5E7C);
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
    assert_eq!(remask_v1(&code, 0, 0x5412), expected);
}
