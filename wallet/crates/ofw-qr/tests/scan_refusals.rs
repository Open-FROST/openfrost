//! Refusal, hostile-frame and cap tests for `ofw_qr::scan`.
//!
//! Random-noise frames come from the deterministic xorshift64 helper in `common_qr`.

mod common_qr;

use common_qr::{draw_finder_decoy, embed_in_canvas, render_luma, Rng};
use ofw_qr::qr::{EcLevel, QrCode};
use ofw_qr::scan::{read, Frame, FrameError, MAX_CODES_PER_FRAME, MAX_FRAME_SIDE};

#[test]
fn frame_new_reports_every_frame_error() {
    assert_eq!(Frame::new(&[], 0, 8, 8).unwrap_err(), FrameError::Empty);
    assert_eq!(Frame::new(&[], 8, 0, 8).unwrap_err(), FrameError::Empty);
    assert_eq!(
        Frame::new(&[], MAX_FRAME_SIDE + 1, 8, MAX_FRAME_SIDE + 1).unwrap_err(),
        FrameError::TooLarge
    );
    assert_eq!(
        Frame::new(&[], 8, MAX_FRAME_SIDE + 1, 8).unwrap_err(),
        FrameError::TooLarge
    );
    assert_eq!(
        Frame::new(&[0; 64], 16, 4, 15).unwrap_err(),
        FrameError::BadStride
    );
    assert_eq!(
        Frame::new(&[0; 63], 16, 4, 16).unwrap_err(),
        FrameError::ShortBuffer
    );
    assert_eq!(
        Frame::new(&[0; 64], 4, 4, usize::MAX).unwrap_err(),
        FrameError::ShortBuffer
    );
}

#[test]
fn blank_and_random_frames_return_empty() {
    let side = 320usize;
    let all_black = vec![0u8; side * side];
    let frame = Frame::new(&all_black, side, side, side).unwrap();
    assert!(read(&frame).is_empty());

    let all_white = vec![255u8; side * side];
    let frame = Frame::new(&all_white, side, side, side).unwrap();
    assert!(read(&frame).is_empty());

    let mut rng = Rng::new(0xDEAD_BEEF_CAFE_BABE);
    let random: Vec<u8> = (0..side * side)
        .map(|_| (rng.next_u64() & 0xFF) as u8)
        .collect();
    let frame = Frame::new(&random, side, side, side).unwrap();
    assert!(read(&frame).is_empty());
}

#[test]
fn tiled_finder_flood_stays_within_caps_and_returns_nothing_wrong() {
    // Tile a 1,280x720 frame with over 800 crisp 7x7 finder-like squares at scale 2.
    let (width, height, tile) = (1_280usize, 720usize, 32usize);
    let mut canvas = vec![255u8; width * height];
    for y in (4..height - 20).step_by(tile) {
        for x in (4..width - 20).step_by(tile) {
            draw_finder_decoy(&mut canvas, width, x, y, 2);
        }
    }
    let frame = Frame::new(&canvas, width, height, width).unwrap();
    let found = read(&frame);
    assert!(found.is_empty(), "decoy flood must decode no fake payload");
}

fn blit_code(canvas: &mut [u8], width: usize, text: &str, ox: usize, oy: usize) {
    let code = QrCode::encode(text.as_bytes(), EcLevel::M, 1).unwrap();
    let (side, qr) = render_luma(&code, 4);
    let sub = embed_in_canvas(side, &qr, side, side, 0, 0);
    for y in 0..side {
        let dst = (oy + y) * width + ox;
        canvas[dst..dst + side].copy_from_slice(&sub[y * side..(y + 1) * side]);
    }
}

fn assert_unique(items: &[Vec<u8>]) {
    for i in 0..items.len() {
        for j in (i + 1)..items.len() {
            assert_ne!(items[i], items[j], "duplicate payload at {i} and {j}");
        }
    }
}

#[test]
fn deduplicates_and_caps_payloads_per_frame() {
    // Two copies of one QR code must collapse to a single payload.
    let (dup_w, dup_h) = (460usize, 240usize);
    let mut dup_canvas = vec![255u8; dup_w * dup_h];
    let dup_text = "UR:MULTI/SAME";
    blit_code(&mut dup_canvas, dup_w, dup_text, 20, 20);
    blit_code(&mut dup_canvas, dup_w, dup_text, 230, 20);
    let dup_frame = Frame::new(&dup_canvas, dup_w, dup_h, dup_w).unwrap();
    let dup_found = read(&dup_frame);
    assert_eq!(dup_found, vec![dup_text.as_bytes().to_vec()]);
    assert_unique(&dup_found);

    // Five distinct QR codes must return exactly MAX_CODES_PER_FRAME (4) unique payloads.
    let (width, height) = (1_100usize, 240usize);
    let mut canvas = vec![255u8; width * height];
    let mut payloads = Vec::new();
    for idx in 0..5usize {
        let text = format!("UR:MULTI/ITEM-{idx}");
        blit_code(&mut canvas, width, &text, 20 + idx * 210, 20);
        payloads.push(text.into_bytes());
    }
    let frame = Frame::new(&canvas, width, height, width).unwrap();
    let found = read(&frame);
    assert_eq!(found.len(), MAX_CODES_PER_FRAME);
    assert_unique(&found);
    for item in &found {
        assert!(payloads.contains(item));
    }
}

fn draw_alignment_decoy(buf: &mut [u8], width: usize, ox: usize, oy: usize, scale: usize) {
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

fn carbon_frame(step: isize) -> (usize, Vec<u8>) {
    let side = 640usize;
    let mut canvas = vec![255u8; side * side];
    for d in [-step, 0, step] {
        draw_finder_decoy(&mut canvas, side, 40, (40isize + d) as usize, 3);
        draw_finder_decoy(&mut canvas, side, 544, (40isize + d) as usize, 3);
        draw_finder_decoy(&mut canvas, side, (40isize + d) as usize, 544, 3);
    }
    draw_alignment_decoy(&mut canvas, side, 535, 535, 3);
    (side, canvas)
}

fn codex_frame() -> (usize, Vec<u8>) {
    let side = 1_100usize;
    let mut canvas = vec![255u8; side * side];
    let coords = [20usize, 360, 700, 1_040];
    for &y in &coords {
        for &x in &coords {
            draw_finder_decoy(&mut canvas, side, x, y, 2);
        }
    }
    (side, canvas)
}

#[test]
fn hostile_v40_decoy_frames_finish_empty() {
    for step in [7isize, 24] {
        let (side, buf) = carbon_frame(step);
        let frame = Frame::new(&buf, side, side, side).unwrap();
        assert!(read(&frame).is_empty(), "carbon decoy frame step {step}");
    }
    let (side, buf) = codex_frame();
    let frame = Frame::new(&buf, side, side, side).unwrap();
    assert!(read(&frame).is_empty(), "codex 16-finder decoy frame");
}
