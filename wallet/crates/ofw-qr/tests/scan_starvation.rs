//! Integration tests for finder-candidate and triple-pool starvation under look-alikes and
//! multi-code frames.

mod common_qr;

use common_qr::{draw_finder_decoy, embed_in_canvas, render_luma, Rng};
use ofw_qr::qr::{EcLevel, QrCode};
use ofw_qr::scan::{read, Frame, MAX_CODES_PER_FRAME};

#[rustfmt::skip]
const CRASH_PAYLOAD: &[u8] = &[
    0x6F, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1B, 0x80, 0x64, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x59, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x09,
    0x22, 0x09, 0x09, 0x09, 0x09, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3B, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1B, 0x80, 0x64, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x59, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09,
    0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0A, 0xB3, 0x42,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09,
    0x09, 0x02, 0x00, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x08, 0x10, 0x09, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0xE7, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xE7, 0x10, 0x08, 0x00,
    0x00, 0x00, 0x00, 0x09, 0x09, 0xB9, 0x00, 0x00, 0x00, 0x00, 0xB9, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09,
    0x02, 0x00, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x09, 0x08, 0x10, 0x09, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0xE7, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xE7, 0x10, 0x08, 0x00, 0x00,
    0x00, 0x00, 0x09, 0x09, 0xB9, 0x00, 0x00, 0x00, 0x00, 0xB9, 0x00,
];

fn blit_square(canvas: &mut [u8], width: usize, ox: usize, oy: usize, side: usize, src: &[u8]) {
    for y in 0..side {
        let dst = (oy + y) * width + ox;
        canvas[dst..dst + side].copy_from_slice(&src[y * side..(y + 1) * side]);
    }
}

fn render_code_row(count: usize, width: usize, height: usize) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut canvas = vec![255u8; width * height];
    let mut payloads = Vec::with_capacity(count);
    for idx in 0..count {
        let text = format!("UR:ROW/CODE-{idx}");
        let code = QrCode::encode(text.as_bytes(), EcLevel::M, 1).unwrap();
        let (side, qr) = render_luma(&code, 4);
        let sub = embed_in_canvas(side, &qr, side, side, 0, 0);
        blit_square(&mut canvas, width, 20 + idx * 210, 20, side, &sub);
        payloads.push(text.into_bytes());
    }
    (canvas, payloads)
}

fn zero_heavy_payload(rng: &mut Rng, index: usize) -> Vec<u8> {
    let len = (rng.next_u64() % 1_200) as usize + 1;
    let zero_mode = index.is_multiple_of(2);
    (0..len)
        .map(|_| {
            let r = rng.next_u64();
            if zero_mode {
                if r.is_multiple_of(4) {
                    (r >> 8) as u8
                } else {
                    0
                }
            } else if r.is_multiple_of(8) {
                (r >> 8) as u8
            } else {
                9
            }
        })
        .collect()
}

#[test]
fn reads_fuzz_crash_version_17_q_across_scales() {
    let code = QrCode::encode(CRASH_PAYLOAD, EcLevel::Q, 1).unwrap();
    assert_eq!(code.version(), 17);
    for scale in 1..=5 {
        let (side, pixels) = render_luma(&code, scale);
        let frame = Frame::new(&pixels, side, side, side).unwrap();
        assert_eq!(read(&frame), vec![CRASH_PAYLOAD.to_vec()], "scale {scale}");
    }
}

#[test]
fn reads_version_40_l_repeated_ff_00_00_at_scale_2() {
    let payload: Vec<u8> = (0..2_953usize)
        .map(|i| if i.is_multiple_of(3) { 0xFF } else { 0x00 })
        .collect();
    let code = QrCode::encode(&payload, EcLevel::L, 1).unwrap();
    assert_eq!(code.version(), 40);
    let (side, pixels) = render_luma(&code, 2);
    let frame = Frame::new(&pixels, side, side, side).unwrap();
    assert_eq!(read(&frame), vec![payload]);
}

#[test]
fn reads_zero_heavy_sweep_without_failures() {
    // Advance through all 60 payloads from the reference sweep and check every previously
    // failing seed (10, 18, 38, 46, 48) plus every sixth payload across all levels and scales.
    let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15);
    let mut failures = Vec::new();
    for i in 0..60usize {
        let payload = zero_heavy_payload(&mut rng, i);
        if !i.is_multiple_of(6) && !matches!(i, 10 | 18 | 38 | 46 | 48) {
            continue;
        }
        for ec in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H] {
            let Ok(code) = QrCode::encode(&payload, ec, 1) else {
                continue;
            };
            for scale in 1..=4 {
                let (side, pixels) = render_luma(&code, scale);
                let frame = Frame::new(&pixels, side, side, side).unwrap();
                if read(&frame) != vec![payload.clone()] {
                    failures.push(format!("i={i} {:?} v{} s{scale}", ec, code.version()));
                }
            }
        }
    }
    assert!(failures.is_empty(), "sweep failures: {failures:?}");
}

#[test]
fn reads_row_of_five_and_six_codes_up_to_cap() {
    for (count, width) in [(5usize, 1_100usize), (6, 1_300)] {
        let (canvas, payloads) = render_code_row(count, width, 200);
        let frame = Frame::new(&canvas, width, 200, width).unwrap();
        let found = read(&frame);
        assert_eq!(found.len(), MAX_CODES_PER_FRAME, "row of {count}");
        for item in &found {
            assert!(payloads.contains(item));
        }
    }
}

/// A 7x7 shape whose horizontal and vertical runs read 1:1:3:1:1 but whose corners are open, so
/// a diagonal through its centre never meets an outer ring.
const OPEN_CORNER_DECOY: [&[u8; 7]; 7] = [
    b"..###..", b".......", b"#.###.#", b"#.###.#", b"#.###.#", b".......", b"..###..",
];

#[test]
fn reads_scale_1_code_beside_open_corner_decoys() {
    // 48 decoys fill the 48-candidate pool unless the reader ranks shapes that pass the diagonal
    // checks above shapes that pass only the horizontal and vertical checks.
    let side = 140usize;
    let mut canvas = vec![255u8; side * side];
    for i in 0..48usize {
        let (ox, oy) = (4 + 12 * (i % 8), 4 + 12 * (i / 8));
        for (dy, row) in OPEN_CORNER_DECOY.iter().enumerate() {
            for (dx, &cell) in row.iter().enumerate() {
                if cell == b'#' {
                    canvas[(oy + dy) * side + ox + dx] = 0;
                }
            }
        }
    }
    let code = QrCode::encode(b"HELLO", EcLevel::H, 1).unwrap();
    let (qr_side, qr) = render_luma(&code, 1);
    blit_square(&mut canvas, side, 100, 100, qr_side, &qr);
    let frame = Frame::new(&canvas, side, side, side).unwrap();
    assert_eq!(read(&frame), vec![b"HELLO".to_vec()]);
}

#[test]
fn reads_real_code_below_decoy_flood_and_stays_bounded() {
    let (width, height) = (1_280usize, 720usize);
    let mut canvas = vec![255u8; width * height];
    for y in (4..460).step_by(28) {
        for x in (4..width - 20).step_by(28) {
            draw_finder_decoy(&mut canvas, width, x, y, 2);
        }
    }
    let payload = b"UR:FROST-ENVELOPE/BELOW-DECOYS";
    let code = QrCode::encode(payload, EcLevel::M, 1).unwrap();
    let (side, qr) = render_luma(&code, 4);
    blit_square(&mut canvas, width, 540, 500, side, &qr);

    let frame = Frame::new(&canvas, width, height, width).unwrap();
    assert_eq!(read(&frame), vec![payload.to_vec()]);
}
