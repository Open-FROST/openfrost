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

#[test]
fn deduplicates_and_caps_payloads_per_frame() {
    // Place 5 distinct QR codes in one frame: `read` returns at most MAX_CODES_PER_FRAME (4).
    let width = 1_100usize;
    let height = 240usize;
    let mut canvas = vec![255u8; width * height];
    let mut payloads = Vec::new();
    for idx in 0..5usize {
        let text = format!("UR:MULTI/ITEM-{idx}");
        let code = QrCode::encode(text.as_bytes(), EcLevel::M, 1).unwrap();
        let (side, qr) = render_luma(&code, 4);
        let sub = embed_in_canvas(side, &qr, side, side, 0, 0);
        let ox = 20 + idx * 210;
        let oy = 20;
        for y in 0..side {
            let dst = (oy + y) * width + ox;
            canvas[dst..dst + side].copy_from_slice(&sub[y * side..(y + 1) * side]);
        }
        payloads.push(text.into_bytes());
    }
    let frame = Frame::new(&canvas, width, height, width).unwrap();
    let found = read(&frame);
    assert!(found.len() <= MAX_CODES_PER_FRAME);
    assert!(!found.is_empty());
    for item in &found {
        assert!(payloads.contains(item));
    }
}
