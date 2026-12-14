//! End-to-end camera-frame reading tests for clean QR renders across scales, UR payloads, stride
//! layouts and large 1080p / 4K frames.

mod common_qr;

use common_qr::{embed_in_canvas, render_luma, repack_with_stride};
use ofw_qr::qr::{EcLevel, QrCode};
use ofw_qr::scan::{read, Frame};

fn ur_like_payload(len: usize) -> Vec<u8> {
    let prefix = b"UR:FROST-ENVELOPE/1-4/";
    let alphabet = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-./:";
    let mut out = prefix.to_vec();
    while out.len() < len {
        out.push(alphabet[(out.len() * 17 + 5) % alphabet.len()]);
    }
    out.truncate(len);
    out
}

#[test]
fn reads_clean_codes_at_scales_1_through_8() {
    let payload = b"UR:FROST-ENVELOPE/1-3/CLEAN-SCALES";
    let code = QrCode::encode(payload, EcLevel::M, 1).unwrap();
    for scale in 1..=8 {
        let (side, pixels) = render_luma(&code, scale);
        let frame = Frame::new(&pixels, side, side, side).unwrap();
        assert_eq!(read(&frame), vec![payload.to_vec()], "scale {scale}");
    }
}

#[test]
fn reads_900_char_ur_string_at_scales_2_through_6() {
    let payload = ur_like_payload(900);
    let code = QrCode::encode(&payload, EcLevel::L, 1).unwrap();
    for scale in 2..=6 {
        let (side, pixels) = render_luma(&code, scale);
        let frame = Frame::new(&pixels, side, side, side).unwrap();
        assert_eq!(
            read(&frame),
            vec![payload.clone()],
            "900-char scale {scale}"
        );
    }
}

#[test]
fn reads_wider_stride_and_omitted_last_row_padding() {
    let payload = b"UR:FROST-ENVELOPE/STRIDE-CHECK";
    let code = QrCode::encode(payload, EcLevel::M, 1).unwrap();
    let (side, tight) = render_luma(&code, 4);
    let stride = side + 29;

    let padded = repack_with_stride(&tight, side, side, stride, false);
    let frame = Frame::new(&padded, side, side, stride).unwrap();
    assert_eq!(read(&frame), vec![payload.to_vec()]);

    let short_tail = repack_with_stride(&tight, side, side, stride, true);
    let frame = Frame::new(&short_tail, side, side, stride).unwrap();
    assert_eq!(read(&frame), vec![payload.to_vec()]);
}

#[test]
fn reads_off_centre_in_1080p_and_4k_frames() {
    let payload = b"UR:FROST-ENVELOPE/OFF-CENTRE-FRAME";
    let code = QrCode::encode(payload, EcLevel::M, 1).unwrap();

    // 1,920 x 1,080 frame with code placed off-centre.
    let (side_hd, qr_hd) = render_luma(&code, 4);
    let canvas_hd = embed_in_canvas(side_hd, &qr_hd, 1_920, 1_080, 1_320, 610);
    let frame_hd = Frame::new(&canvas_hd, 1_920, 1_080, 1_920).unwrap();
    assert_eq!(read(&frame_hd), vec![payload.to_vec()]);

    // 4,096 x 2,160 frame downsampled by 3x (scale 9 stays 3 px/module).
    let (side_4k, qr_4k) = render_luma(&code, 9);
    let canvas_4k = embed_in_canvas(side_4k, &qr_4k, 4_096, 2_160, 2_900, 1_200);
    let frame_4k = Frame::new(&canvas_4k, 4_096, 2_160, 4_096).unwrap();
    assert_eq!(read(&frame_4k), vec![payload.to_vec()]);
}

#[test]
fn reads_scale_2_edge_payloads_including_single_byte_and_version_40() {
    let cases: &[(&[u8], EcLevel, u8)] = &[
        (b"A", EcLevel::L, 1),
        (b"\x00\xFF\x01\xFE", EcLevel::H, 1),
        (&[b'A'; 4_296], EcLevel::L, 40),
        (&[b'a'; 2_953], EcLevel::L, 40),
    ];
    for &(payload, ec, expected_ver) in cases {
        let code = QrCode::encode(payload, ec, 1).unwrap();
        assert_eq!(code.version(), expected_ver);
        let (side, pixels) = render_luma(&code, 2);
        let frame = Frame::new(&pixels, side, side, side).unwrap();
        assert_eq!(
            read(&frame),
            vec![payload.to_vec()],
            "v{expected_ver} len {}",
            payload.len()
        );
    }
}
