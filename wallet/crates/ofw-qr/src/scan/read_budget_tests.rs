//! Unit tests verifying header pre-checks, centre-first ordering and the per-call point and
//! alignment budgets.

use super::budget::{MAX_ALIGN_PIXELS_PER_READ, MAX_SAMPLE_POINTS_PER_READ};
use super::{
    read, Frame, LAST_ALIGN_PIXELS, LAST_ALIGN_READS, LAST_ALIGN_REFUSED, LAST_FULL_GRIDS,
    LAST_READ_BUDGET_HIT, LAST_SAMPLE_POINTS,
};
use crate::qr::{EcLevel, QrCode, QUIET_ZONE};
use std::cell::Cell;

fn draw_finder(buf: &mut [u8], width: usize, ox: usize, oy: usize, scale: usize) {
    for r in 0..7usize {
        for c in 0..7usize {
            if r.abs_diff(3).max(c.abs_diff(3)) == 2 {
                continue;
            }
            for dy in 0..scale {
                let row = (oy + r * scale + dy) * width + ox + c * scale;
                buf[row..row + scale].fill(0);
            }
        }
    }
}

fn draw_alignment(buf: &mut [u8], width: usize, ox: usize, oy: usize, scale: usize) {
    for r in 0..5usize {
        for c in 0..5usize {
            if r.abs_diff(2).max(c.abs_diff(2)) == 1 {
                continue;
            }
            for dy in 0..scale {
                let row = (oy + r * scale + dy) * width + ox + c * scale;
                buf[row..row + scale].fill(0);
            }
        }
    }
}

/// A 10-pixel checkerboard with a 4x4 grid of scale-10 finders on light pads. Every alignment
/// window then meets a dark run every 20 pixels, and the format modules sample the checkerboard.
fn checkerboard_finder_frame() -> (usize, Vec<u8>) {
    const CELL: usize = 10;
    let side = 1_200usize;
    let mut buf: Vec<u8> = (0..side * side)
        .map(|i| {
            let (x, y) = (i % side, i / side);
            if (x / CELL + y / CELL).is_multiple_of(2) {
                0
            } else {
                255
            }
        })
        .collect();
    for gy in 0..4usize {
        for gx in 0..4usize {
            let (ox, oy) = (60 + gx * 300, 60 + gy * 300);
            for y in oy - CELL..oy + 8 * CELL {
                buf[y * side + ox - CELL..y * side + ox + 8 * CELL].fill(255);
            }
            draw_finder(&mut buf, side, ox, oy, CELL);
        }
    }
    (side, buf)
}

/// Vertical stripes 2 pixels wide with three finders of `cell` pixels a module on light pads. The
/// finders form one version-5 triple, and its alignment windows meet a dark run every 4 pixels.
fn striped_triple_frame(cell: usize) -> (usize, Vec<u8>) {
    let side = 1_200usize;
    let mut buf: Vec<u8> = (0..side * side)
        .map(|i| [0u8, 255][i % side / 2 % 2])
        .collect();
    let far = 100 + 30 * cell;
    for (ox, oy) in [(100usize, 100usize), (far, 100), (100, far)] {
        for y in oy - cell..oy + 8 * cell {
            buf[y * side + ox - cell..y * side + ox + 8 * cell].fill(255);
        }
        draw_finder(&mut buf, side, ox, oy, cell);
    }
    (side, buf)
}

fn render_qr(code: &QrCode, scale: usize) -> (usize, Vec<u8>) {
    let side = (code.size() + 2 * QUIET_ZONE) * scale;
    let mut buf = vec![255u8; side * side];
    for my in 0..code.size() {
        for mx in 0..code.size() {
            if code.is_dark(mx, my) {
                let (x0, y0) = ((mx + QUIET_ZONE) * scale, (my + QUIET_ZONE) * scale);
                for dy in 0..scale {
                    let row = (y0 + dy) * side + x0;
                    buf[row..row + scale].fill(0);
                }
            }
        }
    }
    (side, buf)
}

fn render_corrupted_qr(code: &QrCode, scale: usize) -> (usize, Vec<u8>) {
    let side = (code.size() + 2 * QUIET_ZONE) * scale;
    let mut buf = vec![255u8; side * side];
    for my in 0..code.size() {
        for mx in 0..code.size() {
            let mut dark = code.is_dark(mx, my);
            // Flip the modules inside a box that leaves the finders, timing, format and version
            // modules and the bottom-right alignment pattern intact. Header pre-checks then pass
            // and Reed-Solomon decoding fails. The box flips inner alignment patterns too.
            let in_corrupt_box = if code.size() == 21 {
                mx >= 9 && my >= 9
            } else {
                mx >= 9 && my >= 9 && mx + 9 < code.size() && my + 9 < code.size()
            };
            if in_corrupt_box {
                dark = !dark;
            }
            if dark {
                let (x0, y0) = ((mx + QUIET_ZONE) * scale, (my + QUIET_ZONE) * scale);
                for dy in 0..scale {
                    let row = (y0 + dy) * side + x0;
                    buf[row..row + scale].fill(0);
                }
            }
        }
    }
    (side, buf)
}

fn blit(canvas: &mut [u8], width: usize, ox: usize, oy: usize, side: usize, src: &[u8]) {
    for y in 0..side {
        let dst = (oy + y) * width + ox;
        canvas[dst..dst + side].copy_from_slice(&src[y * side..(y + 1) * side]);
    }
}

#[test]
fn header_precheck_skips_full_grids_on_decoy_frames() {
    let side = 640usize;
    let mut carbon = vec![255u8; side * side];
    for d in [-24isize, 0, 24] {
        draw_finder(&mut carbon, side, 40, (40 + d) as usize, 3);
        draw_finder(&mut carbon, side, 544, (40 + d) as usize, 3);
        draw_finder(&mut carbon, side, (40 + d) as usize, 544, 3);
    }
    draw_alignment(&mut carbon, side, 535, 535, 3);
    let frame = Frame::new(&carbon, side, side, side).unwrap();
    assert!(read(&frame).is_empty());
    assert_eq!(LAST_FULL_GRIDS.with(Cell::get), 0);
    assert!(LAST_SAMPLE_POINTS.with(Cell::get) < 100_000);

    let xside = 1_100usize;
    let mut codex = vec![255u8; xside * xside];
    for y in [20usize, 360, 700, 1_040] {
        for x in [20usize, 360, 700, 1_040] {
            draw_finder(&mut codex, xside, x, y, 2);
        }
    }
    let frame = Frame::new(&codex, xside, xside, xside).unwrap();
    assert!(read(&frame).is_empty());
    assert_eq!(LAST_FULL_GRIDS.with(Cell::get), 0);
    assert!(LAST_SAMPLE_POINTS.with(Cell::get) < 100_000);
}

#[test]
fn clean_code_after_damaged_codes_still_reads() {
    // Twelve damaged codes keep valid format words but fail Reed-Solomon correction. Their
    // grids must not use up a grid allowance before the clean thirteenth code gets its turn.
    let code = QrCode::encode(b"BUDGET-V1", EcLevel::L, 1).unwrap();
    let (tile, damaged) = render_corrupted_qr(&code, 2);
    let (clean_side, clean) = render_qr(&code, 2);
    assert_eq!(clean_side, tile);
    let (width, height) = (13 * tile + 16, tile + 16);
    let mut canvas = vec![255u8; width * height];
    for i in 0..13usize {
        let src = if i < 12 { &damaged } else { &clean };
        blit(&mut canvas, width, 8 + i * tile, 8, tile, src);
    }
    let frame = Frame::new(&canvas, width, height, width).unwrap();
    assert_eq!(read(&frame), vec![b"BUDGET-V1".to_vec()]);
}

#[test]
fn clean_code_reads_before_majority_retries_of_damaged_codes() {
    // Each damaged version-40 triple costs about 63,000 points of centre grids and 314,000 of
    // majority grids. Retrying each triple right after its centre grids would spend the
    // 1,000,000-point budget on three damaged codes before the clean code's turn.
    let payload = vec![0x5Au8; 2_000];
    let code = QrCode::encode(&payload, EcLevel::L, 40).unwrap();
    let (tile, damaged) = render_corrupted_qr(&code, 2);
    let (_, clean) = render_qr(&code, 2);
    let side = tile * 2 + 16;
    let mut canvas = vec![255u8; side * side];
    for r in 0..2usize {
        for c in 0..2usize {
            // The clean code sits farthest from the origin, so its triple comes last.
            let src = if (r, c) == (1, 1) { &clean } else { &damaged };
            blit(&mut canvas, side, 8 + c * tile, 8 + r * tile, tile, src);
        }
    }
    let frame = Frame::new(&canvas, side, side, side).unwrap();
    assert_eq!(read(&frame), vec![payload]);
}

#[test]
fn sample_point_budget_stops_corrupted_v40_codes() {
    let payload = vec![0x5Au8; 2_000];
    let code = QrCode::encode(&payload, EcLevel::L, 40).unwrap();
    let (tile, qr) = render_corrupted_qr(&code, 2);
    let side = tile * 2 + 16;
    let mut canvas = vec![255u8; side * side];
    for r in 0..2usize {
        for c in 0..2usize {
            blit(&mut canvas, side, 8 + c * tile, 8 + r * tile, tile, &qr);
        }
    }
    let frame = Frame::new(&canvas, side, side, side).unwrap();
    assert!(read(&frame).is_empty());
    assert!(LAST_READ_BUDGET_HIT.with(Cell::get));
    assert_eq!(
        LAST_SAMPLE_POINTS.with(Cell::get),
        MAX_SAMPLE_POINTS_PER_READ
    );
}

#[test]
fn alignment_budget_charges_only_pixels_read() {
    // At 10 pixels a module the 2-pixel runs never fit, so no hit reserves its cost. At 2 pixels a
    // module they fit, so each hit reserves its largest cost and gets back the reads it skipped.
    for cell in [10usize, 2] {
        let (side, buf) = striped_triple_frame(cell);
        let frame = Frame::new(&buf, side, side, side).unwrap();
        assert!(read(&frame).is_empty(), "cell {cell}");
        let charged = LAST_ALIGN_PIXELS.with(Cell::get);
        assert!(charged > 0, "cell {cell}");
        assert!(
            charged < MAX_ALIGN_PIXELS_PER_READ / 4,
            "cell {cell}: {charged}"
        );
        assert_eq!(charged, LAST_ALIGN_READS.with(Cell::get), "cell {cell}");
        assert!(!LAST_ALIGN_REFUSED.with(Cell::get), "cell {cell}");
    }
}

#[test]
fn alignment_budget_stops_checkerboard_searches() {
    let (side, buf) = checkerboard_finder_frame();
    let frame = Frame::new(&buf, side, side, side).unwrap();
    assert!(read(&frame).is_empty());
    assert!(LAST_ALIGN_REFUSED.with(Cell::get));
    // A refusal can leave part of a charged row unread, so reads may fall short of the charges.
    let reads = LAST_ALIGN_READS.with(Cell::get);
    assert!(reads <= LAST_ALIGN_PIXELS.with(Cell::get));
    assert!(reads <= MAX_ALIGN_PIXELS_PER_READ, "{reads} reads");
}
