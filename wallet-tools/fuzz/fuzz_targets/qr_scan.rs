//! This fuzz target drives `ofw_qr::scan::read` in three modes chosen by the first input byte.
//! Mode 0 feeds raw grayscale frames up to `MAX_FRAME_SIDE` pixels a side. Most raw inputs derive
//! valid strides from the width plus small padding so inputs reach both QR-sized frames and
//! downsampling. One eighth of raw inputs pass input-chosen dimensions and stride directly to
//! `Frame::new` so `BadStride`, `ShortBuffer` and other refusals stay reachable.
//! Mode 1 encodes fuzz bytes as a `QrCode` and renders at scale 2. It asserts no read for empty
//! input and an exact round-trip otherwise.
//! Mode 2 encodes fuzz bytes, flips up to 64 modules, renders at scale 2 and checks bounds.
//! With no flipped modules, mode 2 asserts no read for empty input and an exact match otherwise.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_qr::qr::{EcLevel, QrCode, QUIET_ZONE};
use ofw_qr::scan::{read, Frame, MAX_CODES_PER_FRAME, MAX_FRAME_SIDE};

const COMPACT_RAW_WIDTH: usize = 256;
const MAX_STRIDE_PAD: usize = 16;
const MAX_QR_PAYLOAD: usize = 7_089;
const ROUND_TRIP_SCALE: usize = 2;
const MAX_MODULE_FLIPS: usize = 64;

fn ec_level_from_bits(bits: u8) -> EcLevel {
    match bits & 3 {
        0 => EcLevel::L,
        1 => EcLevel::M,
        2 => EcLevel::Q,
        _ => EcLevel::H,
    }
}

fn qr_to_grid(code: &QrCode) -> Vec<bool> {
    let size = code.size();
    let mut modules = Vec::with_capacity(size * size);
    for my in 0..size {
        for mx in 0..size {
            modules.push(code.is_dark(mx, my));
        }
    }
    modules
}

fn render_grid_scale_2(size: usize, modules: &[bool]) -> (usize, Vec<u8>) {
    let total = size + 2 * QUIET_ZONE;
    let side = total * ROUND_TRIP_SCALE;
    let mut pixels = vec![255u8; side * side];
    for my in 0..size {
        for mx in 0..size {
            if !modules[my * size + mx] {
                continue;
            }
            let y0 = (my + QUIET_ZONE) * ROUND_TRIP_SCALE;
            let x0 = (mx + QUIET_ZONE) * ROUND_TRIP_SCALE;
            for dy in 0..ROUND_TRIP_SCALE {
                let start = (y0 + dy) * side + x0;
                pixels[start..start + ROUND_TRIP_SCALE].fill(0);
            }
        }
    }
    (side, pixels)
}

fn raw_frame_geometry(selector: u8, head: &[u8], avail: usize) -> (usize, usize, usize) {
    let w_raw = usize::from(u16::from_le_bytes([head[0], head[1]]));
    let h_raw = usize::from(u16::from_le_bytes([head[2], head[3]]));
    let s_raw = usize::from(u16::from_le_bytes([head[4], head[5]]));
    if (selector & 7) == 0 || avail == 0 {
        // Reserve one eighth of raw inputs with a raw stride so Frame::new refusals including
        // BadStride, ShortBuffer, Empty and TooLarge stay reachable.
        let width = w_raw % (MAX_FRAME_SIDE + 2);
        let height = h_raw % (MAX_FRAME_SIDE + 2);
        return (width, height, s_raw);
    }
    let width_cap = if (selector & 7) <= 3 {
        MAX_FRAME_SIDE
    } else {
        COMPACT_RAW_WIDTH
    };
    let max_w = avail.min(width_cap).max(1);
    let width = (w_raw % max_w) + 1;
    let stride = width.saturating_add(s_raw % MAX_STRIDE_PAD);
    let max_h = ((avail - width) / stride + 1).min(MAX_FRAME_SIDE);
    let height = (h_raw % max_h) + 1;
    (width, height, stride)
}

fn assert_expected_decode(decoded: &[Vec<u8>], payload: &[u8]) {
    if payload.is_empty() {
        assert!(decoded.is_empty());
    } else {
        assert_eq!(decoded, &[payload.to_vec()]);
    }
}

fn fuzz_raw_frame(selector: u8, data: &[u8]) {
    let Some((head, pixels)) = data.split_at_checked(6) else {
        return;
    };
    let (width, height, stride) = raw_frame_geometry(selector, head, pixels.len());
    let Ok(frame) = Frame::new(pixels, width, height, stride) else {
        return;
    };
    let payloads = read(&frame);
    assert!(payloads.len() <= MAX_CODES_PER_FRAME);
    for payload in &payloads {
        assert!((1..=MAX_QR_PAYLOAD).contains(&payload.len()));
    }
}

fn fuzz_round_trip(selector: u8, payload: &[u8]) {
    let ec_level = ec_level_from_bits(selector);
    let Ok(code) = QrCode::encode(payload, ec_level, 1) else {
        return;
    };
    let modules = qr_to_grid(&code);
    let (side, pixels) = render_grid_scale_2(code.size(), &modules);
    let Ok(frame) = Frame::new(&pixels, side, side, side) else {
        panic!("rendered scale-2 QR frame exceeded Frame::new bounds");
    };
    let decoded = read(&frame);
    assert_expected_decode(&decoded, payload);
}

fn split_flipped_input(data: &[u8]) -> (&[u8], &[u8]) {
    let Some((head, body)) = data.split_at_checked(2) else {
        return (data, &[]);
    };
    let len_raw = usize::from(u16::from_le_bytes([head[0], head[1]]));
    let max_payload = body.len().min(MAX_QR_PAYLOAD);
    body.split_at(len_raw % (max_payload + 1))
}

fn apply_module_flips(size: usize, modules: &mut [bool], flips_input: &[u8]) -> bool {
    let mut flipped_mask = vec![false; size * size];
    if let Some((&count_raw, coords)) = flips_input.split_first() {
        let wanted = usize::from(count_raw) % (MAX_MODULE_FLIPS + 1);
        for pair in coords.chunks_exact(2).take(wanted) {
            let mx = usize::from(pair[0]) % size;
            let my = usize::from(pair[1]) % size;
            let idx = my * size + mx;
            modules[idx] = !modules[idx];
            flipped_mask[idx] = !flipped_mask[idx];
        }
    }
    flipped_mask.iter().any(|&flag| flag)
}

fn fuzz_flipped_modules(selector: u8, data: &[u8]) {
    let ec_level = ec_level_from_bits(selector);
    let (payload, flips_input) = split_flipped_input(data);
    let Ok(code) = QrCode::encode(payload, ec_level, 1) else {
        return;
    };
    let size = code.size();
    let mut modules = qr_to_grid(&code);
    let any_flipped = apply_module_flips(size, &mut modules, flips_input);

    let (side, pixels) = render_grid_scale_2(size, &modules);
    let Ok(frame) = Frame::new(&pixels, side, side, side) else {
        panic!("rendered scale-2 QR frame exceeded Frame::new bounds");
    };
    let decoded = read(&frame);
    assert!(decoded.len() <= MAX_CODES_PER_FRAME);
    for item in &decoded {
        assert!((1..=MAX_QR_PAYLOAD).contains(&item.len()));
    }
    if !any_flipped {
        assert_expected_decode(&decoded, payload);
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    match mode % 3 {
        0 => fuzz_raw_frame(mode / 3, rest),
        1 => fuzz_round_trip(mode / 3, rest),
        _ => fuzz_flipped_modules(mode / 3, rest),
    }
});
