//! This fuzz target feeds arbitrary grayscale frames to `ofw_qr::scan::read` and checks that every
//! decoded payload fits QR version 40-L capacity without panicking. A second mode encodes fuzz
//! bytes as a `QrCode`, renders at scale 2, reads back and asserts the payload matches.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_qr::qr::{EcLevel, QrCode, QUIET_ZONE};
use ofw_qr::scan::{read, Frame, MAX_CODES_PER_FRAME};

const MAX_FUZZ_SIDE: usize = 512;
const MAX_QR_PAYLOAD: usize = 7_089;
const ROUND_TRIP_SCALE: usize = 2;

fn render_scale_2(code: &QrCode) -> (usize, Vec<u8>) {
    let total = code.size() + 2 * QUIET_ZONE;
    let side = total * ROUND_TRIP_SCALE;
    let mut pixels = vec![255u8; side * side];
    for my in 0..code.size() {
        for mx in 0..code.size() {
            if !code.is_dark(mx, my) {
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

fn fuzz_raw_frame(data: &[u8]) {
    if data.len() < 6 {
        return;
    }
    let width = usize::from(u16::from_le_bytes([data[0], data[1]])) % MAX_FUZZ_SIDE + 1;
    let height = usize::from(u16::from_le_bytes([data[2], data[3]])) % MAX_FUZZ_SIDE + 1;
    let stride = usize::from(u16::from_le_bytes([data[4], data[5]]));
    let Ok(frame) = Frame::new(&data[6..], width, height, stride) else {
        return;
    };
    let payloads = read(&frame);
    assert!(payloads.len() <= MAX_CODES_PER_FRAME);
    for payload in &payloads {
        assert!(payload.len() <= MAX_QR_PAYLOAD);
    }
}

fn fuzz_round_trip(selector: u8, payload: &[u8]) {
    let ec_level = match (selector >> 1) & 3 {
        0 => EcLevel::L,
        1 => EcLevel::M,
        2 => EcLevel::Q,
        _ => EcLevel::H,
    };
    let Ok(code) = QrCode::encode(payload, ec_level, 1) else {
        return;
    };
    let (side, pixels) = render_scale_2(&code);
    let Ok(frame) = Frame::new(&pixels, side, side, side) else {
        panic!("rendered scale-2 QR frame exceeded Frame::new bounds");
    };
    let decoded = read(&frame);
    assert_eq!(decoded, vec![payload.to_vec()]);
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    if mode & 1 == 0 {
        fuzz_raw_frame(rest);
    } else {
        fuzz_round_trip(mode, rest);
    }
});
