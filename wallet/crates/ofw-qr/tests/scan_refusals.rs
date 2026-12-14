//! Refusal, hostile-frame and cap tests for `ofw_qr::scan`.
//!
//! Random-noise frames come from the deterministic xorshift64 helper in `common_qr`.

mod common_qr;

use common_qr::{draw_finder_decoy, embed_in_canvas, render_luma, Rng};
use ofw_qr::qr::{EcLevel, QrCode, QUIET_ZONE};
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
fn tiled_finder_flood_returns_nothing_wrong() {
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

/// Draws three version-3 finders on 9x9 light pads over a 140x140 diagonal-stripe patch.
/// The stripe pattern (`(mx + my) % 3 == 0`) matches mask 3 format BCH within distance 3 and
/// unmasks every data and parity codeword to zero.
fn draw_stripe_decoy(canvas: &mut [u8], width: usize, ox: usize, oy: usize) {
    const SCALE: usize = 4;
    let patch = 35 * SCALE;
    for dy in 0..patch {
        for dx in 0..patch {
            if (dx / SCALE + dy / SCALE).is_multiple_of(3) {
                canvas[(oy + dy) * width + ox + dx] = 0;
            }
        }
    }
    let (fx0, fy0) = (ox + 3 * SCALE, oy + 3 * SCALE);
    for (mx, my) in [(0usize, 0usize), (22, 0), (0, 22)] {
        let (px, py) = (fx0 + mx * SCALE, fy0 + my * SCALE);
        for y in py - SCALE..py + 8 * SCALE {
            canvas[y * width + px - SCALE..y * width + px + 8 * SCALE].fill(255);
        }
        draw_finder_decoy(canvas, width, px, py, SCALE);
    }
}

/// Places one isolated light pixel per row across each finder core.
/// The primary pass then misses the finders, while the 3x3 despeckle retry restores every pixel.
fn speckle_finder_cores(buf: &mut [u8], side: usize, qr_size: usize, scale: usize) {
    for (mx, my) in [(0usize, 0usize), (qr_size - 7, 0), (0, qr_size - 7)] {
        let x0 = (mx + QUIET_ZONE + 2) * scale;
        let y0 = (my + QUIET_ZONE + 2) * scale;
        for ry in 0..(3 * scale) {
            let rx = if ry.is_multiple_of(2) { 3 } else { 8 };
            buf[(y0 + ry) * side + x0 + rx] = 255;
        }
    }
}

#[test]
fn empty_encoded_qr_returns_no_read() {
    let code = QrCode::encode(b"", EcLevel::L, 1).unwrap();
    let (side, pixels) = render_luma(&code, 2);
    let frame = Frame::new(&pixels, side, side, side).unwrap();
    assert!(read(&frame).is_empty());
}

#[test]
fn stripe_frame_with_three_finders_returns_empty() {
    let side = 172usize;
    let mut canvas = vec![255u8; side * side];
    draw_stripe_decoy(&mut canvas, side, 16, 16);
    let frame = Frame::new(&canvas, side, side, side).unwrap();
    assert!(read(&frame).is_empty());
}

fn blit_square(canvas: &mut [u8], width: usize, ox: usize, oy: usize, side: usize, src: &[u8]) {
    for y in 0..side {
        let dst = (oy + y) * width + ox;
        canvas[dst..dst + side].copy_from_slice(&src[y * side..(y + 1) * side]);
    }
}

#[test]
fn noisy_code_beside_stripe_decoy_still_reads() {
    let payload = b"UR:FROST-ENVELOPE/DESPECKLE-OK";
    let code = QrCode::encode(payload, EcLevel::M, 1).unwrap();
    let (qr_side, mut qr) = render_luma(&code, 4);
    speckle_finder_cores(&mut qr, qr_side, code.size(), 4);

    let (width, height) = (340usize, 172usize);
    let mut canvas = vec![255u8; width * height];
    draw_stripe_decoy(&mut canvas, width, 16, 16);
    blit_square(&mut canvas, width, 184, 16, qr_side, &qr);
    let frame = Frame::new(&canvas, width, height, width).unwrap();
    assert_eq!(read(&frame), vec![payload.to_vec()]);
}

#[test]
fn noisy_code_beside_three_empty_v40_codes_still_reads() {
    let empty_v40 = QrCode::encode(b"", EcLevel::L, 40).unwrap();
    assert_eq!(empty_v40.version(), 40);
    let (v40_side, v40_px) = render_luma(&empty_v40, 2);

    let payload = b"UR:FROST-ENVELOPE/DESPECKLE-OK";
    let real = QrCode::encode(payload, EcLevel::M, 1).unwrap();
    let (qr_side, mut qr) = render_luma(&real, 4);
    speckle_finder_cores(&mut qr, qr_side, real.size(), 4);

    let (width, height) = (1_150usize, 560usize);
    let mut canvas = vec![255u8; width * height];
    for idx in 0..3usize {
        blit_square(&mut canvas, width, 10 + idx * 380, 10, v40_side, &v40_px);
    }
    blit_square(&mut canvas, width, 10, 400, qr_side, &qr);
    let frame = Frame::new(&canvas, width, height, width).unwrap();
    assert_eq!(read(&frame), vec![payload.to_vec()]);
}
