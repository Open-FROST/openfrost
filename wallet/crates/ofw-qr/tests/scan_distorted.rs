//! Camera-frame QR reading tests under noise, low contrast, illumination gradients, blur,
//! rotations, perspective keystone and mirroring.
//!
//! All noise uses the deterministic xorshift64 generator in `common_qr` rather than OS entropy.

mod common_qr;

use common_qr::{
    add_noise_and_flips, apply_gradient, apply_keystone, box_blur_3x3, mirror_horizontal,
    render_luma, render_luma_levels, rotate_90, rotate_bilinear,
};
use ofw_qr::qr::{EcLevel, QrCode};
use ofw_qr::scan::{read, Frame};

fn ur_like_payload(len: usize) -> Vec<u8> {
    let prefix = b"UR:FROST-ENVELOPE/2-7/";
    let alphabet = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-./:";
    let mut out = prefix.to_vec();
    while out.len() < len {
        out.push(alphabet[(out.len() * 29 + 11) % alphabet.len()]);
    }
    out.truncate(len);
    out
}

#[test]
fn reads_with_noise_and_pixel_flips() {
    for (payload, ec, scale, seed) in [
        (
            b"UR:FROST-ENVELOPE/NOISY-FRAME".to_vec(),
            EcLevel::M,
            4,
            101u64,
        ),
        (ur_like_payload(900), EcLevel::L, 4, 202u64),
    ] {
        let code = QrCode::encode(&payload, ec, 1).unwrap();
        let (side, clean) = render_luma(&code, scale);
        let noisy = add_noise_and_flips(&clean, 60, 2, seed);
        let frame = Frame::new(&noisy, side, side, side).unwrap();
        assert_eq!(read(&frame), vec![payload], "noisy seed {seed}");
    }
}

#[test]
fn reads_low_contrast_and_gradient_and_blur() {
    let payloads = [
        (b"UR:FROST-ENVELOPE/LIGHTING".to_vec(), EcLevel::M),
        (ur_like_payload(900), EcLevel::L),
    ];
    for (payload, ec) in payloads {
        let code = QrCode::encode(&payload, ec, 1).unwrap();

        // Low contrast: dark 90, light 170.
        let (side, low_c) = render_luma_levels(&code, 4, 90, 170);
        let frame = Frame::new(&low_c, side, side, side).unwrap();
        assert_eq!(read(&frame), vec![payload.clone()], "low contrast");

        // Linear light gradient across the frame.
        let (side, clean) = render_luma(&code, 4);
        let grad = apply_gradient(&clean, side, side);
        let frame = Frame::new(&grad, side, side, side).unwrap();
        assert_eq!(read(&frame), vec![payload.clone()], "gradient");

        // 3x3 box blur.
        let blurred = box_blur_3x3(&clean, side, side);
        let frame = Frame::new(&blurred, side, side, side).unwrap();
        assert_eq!(read(&frame), vec![payload], "box blur");
    }
}

#[test]
fn reads_quarter_turn_and_bilinear_rotations() {
    let payloads = [
        (b"UR:FROST-ENVELOPE/ROTATED".to_vec(), EcLevel::M),
        (ur_like_payload(900), EcLevel::L),
    ];
    for (payload, ec) in payloads {
        let code = QrCode::encode(&payload, ec, 1).unwrap();
        let (side, clean) = render_luma(&code, 4);

        for turns in [1usize, 2, 3] {
            let rot = rotate_90(&clean, side, turns);
            let frame = Frame::new(&rot, side, side, side).unwrap();
            assert_eq!(
                read(&frame),
                vec![payload.clone()],
                "rot {} deg",
                turns * 90
            );
        }

        for degrees in [7.0f64, 23.0] {
            let (out_side, rot) = rotate_bilinear(&clean, side, degrees);
            let frame = Frame::new(&rot, out_side, out_side, out_side).unwrap();
            assert_eq!(read(&frame), vec![payload.clone()], "rot {degrees} deg");
        }
    }
}

#[test]
fn reads_mild_keystone_and_mirrored_frames() {
    let payloads = [
        (b"UR:FROST-ENVELOPE/KEYSTONE-MIRROR".to_vec(), EcLevel::M),
        (ur_like_payload(900), EcLevel::L),
    ];
    for (payload, ec) in payloads {
        let code = QrCode::encode(&payload, ec, 2).unwrap();
        let (side, clean) = render_luma(&code, 4);

        let (k_side, warped) = apply_keystone(&clean, side, 0.14);
        let frame = Frame::new(&warped, k_side, k_side, k_side).unwrap();
        assert_eq!(read(&frame), vec![payload.clone()], "keystone");

        let mirrored = mirror_horizontal(&clean, side, side);
        let frame = Frame::new(&mirrored, side, side, side).unwrap();
        assert_eq!(read(&frame), vec![payload], "mirrored");
    }
}
