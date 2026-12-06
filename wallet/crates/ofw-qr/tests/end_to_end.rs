//! End-to-end tests running UR encoding, QR encoding, noisy frame reading and UR decoding
//! together.
//!
//! The PSBT vector comes from BCR-2020-006. Grayscale rendering and deterministic noise come from
//! `common_qr`.

mod common_qr;

use common_qr::{add_noise_and_flips, render_luma, Rng};
use ofw_qr::qr::{EcLevel, QrCode};
use ofw_qr::scan::{read, Frame};
use ofw_qr::ur::{Progress, Received, UrDecoder, UrEncoder, UrMessage, UrType};

const SCALE: usize = 3;
const NOISE_AMP: i16 = 45;
const NOISE_FLIP_PCT: u64 = 1;

const BCR_2020_006_PSBT_HEX: &str = concat!(
    "70736274ff01009a020000000258e87a21b56daf0c23be8e7070456c336f7cbaa5c8757924f545887bb2abdd75000000",
    "0000ffffffff838d0427d0ec650a68aa46bb0b098aea4422c071b2ca78352a077959d07cea1d0100000000ffffffff02",
    "70aaf00800000000160014d85c2b71d0060b09c9886aeb815e50991dda124d00e1f5050000000016001400aea9a2e5f0",
    "f876a588df5546e8742d1d87008f000000000000000000",
);

const BCR_2020_006_PSBT_UR: &str = concat!(
    "UR:PSBT/HDOSJOJKIDJYZMADAENYAOAEAEAEAOHDVSKNCLREJNPEBNCNRNMNJOJOFEJZEOJLKERDONSPKPKKDKYKFELOKG",
    "PRPYUTKPAEAEAEAEAEZMZMZMZMLSLGAADITIWPIHBKISPKFGRKBDASLEWDFYCPRTJSPRSGKSECDRATKKHKTIKEWDCAADAEAE",
    "AEAEZMZMZMZMAOJOPKWTAYAEAEAEAECMAEBBTPHHDNJSTIAMBDASSOLOIMWMLYHYGDNLCATNBGGTAEVYYKAHAEAEAEAECMAE",
    "BBAEPLPTOEVWWTYAKOONLOURGOFGVSJYDPCALTAEMYAEAEAEAEAEAEAEAEAEBKGDCARH",
);

fn make_payload(len: usize, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    (0..len).map(|_| (rng.next_u64() & 0xff) as u8).collect()
}

fn decode_hex(hex: &str) -> Vec<u8> {
    let bytes = hex.as_bytes();
    assert_eq!(bytes.len() % 2, 0);
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0]);
        let lo = hex_nibble(pair[1]);
        out.push((hi << 4) | lo);
    }
    out
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        other => panic!("unexpected hex byte {other}"),
    }
}

fn encode_and_scan(part: &str, min_version: u8, seed: u64) -> (u8, Vec<Vec<u8>>) {
    let code = QrCode::encode(part.as_bytes(), EcLevel::L, min_version).unwrap();
    let (side, clean) = render_luma(&code, SCALE);
    let noisy = add_noise_and_flips(&clean, NOISE_AMP, NOISE_FLIP_PCT, seed);
    let frame = Frame::new(&noisy, side, side, side).unwrap();
    (code.version(), read(&frame))
}

fn run_animated_round_trip(ur_type: UrType, max_fragment_len: usize, seed_base: u64) {
    let payload = make_payload(5_000, seed_base);
    let mut encoder = UrEncoder::new(ur_type, &payload, max_fragment_len).unwrap();
    assert!(!encoder.is_single_part());

    let max_frames = encoder.fragment_count() * 4;
    let parts: Vec<String> = (0..max_frames).map(|_| encoder.next_part()).collect();
    let min_version = parts
        .iter()
        .map(|part| {
            QrCode::encode(part.as_bytes(), EcLevel::L, 1)
                .unwrap()
                .version()
        })
        .max()
        .unwrap();

    let mut decoder = UrDecoder::new();
    let mut dropped = 0usize;
    let mut completed = None;

    for (frame_idx, part) in parts.iter().enumerate() {
        if frame_idx % 4 == 3 {
            dropped += 1;
            continue;
        }
        let (version, scanned) =
            encode_and_scan(part, min_version, seed_base + frame_idx as u64 + 1);
        assert_eq!(version, min_version);
        for raw in scanned {
            if let Received::Complete(message) = decoder.receive(&raw).unwrap() {
                completed = Some(message);
                break;
            }
        }
        if completed.is_some() {
            break;
        }
    }

    assert!(dropped > 0);
    assert_eq!(
        completed,
        Some(UrMessage { ur_type, payload }),
        "type={ur_type:?} max_fragment_len={max_fragment_len}"
    );
}

#[test]
fn multipart_ur_round_trips_through_noisy_frames_with_drops() {
    run_animated_round_trip(UrType::FrostEnvelope, 200, 1_000);
    run_animated_round_trip(UrType::CryptoPsbt, 400, 2_000);
}

#[test]
fn bcr_2020_006_psbt_round_trips_as_single_part_qr() {
    let psbt = decode_hex(BCR_2020_006_PSBT_HEX);
    let mut encoder = UrEncoder::new(UrType::Psbt, &psbt, 400).unwrap();
    assert!(encoder.is_single_part());

    let part = encoder.next_part();
    assert_eq!(part, BCR_2020_006_PSBT_UR);

    let (_, scanned) = encode_and_scan(&part, 1, 3_000);
    assert_eq!(scanned.len(), 1);

    let mut decoder = UrDecoder::new();
    let received = decoder.receive(&scanned[0]).unwrap();
    assert_eq!(
        received,
        Received::Complete(UrMessage {
            ur_type: UrType::Psbt,
            payload: psbt,
        })
    );
}

#[test]
fn frame_without_code_gives_no_payload_and_keeps_decoder_progress() {
    let payload = make_payload(1_000, 4_000);
    let mut encoder = UrEncoder::new(UrType::FrostEnvelope, &payload, 200).unwrap();
    let total = encoder.fragment_count();
    assert!(total > 2);

    let parts: Vec<String> = (0..total).map(|_| encoder.next_part()).collect();
    let min_version = parts
        .iter()
        .map(|part| {
            QrCode::encode(part.as_bytes(), EcLevel::L, 1)
                .unwrap()
                .version()
        })
        .max()
        .unwrap();

    let mut decoder = UrDecoder::new();
    let (_, first_scan) = encode_and_scan(&parts[0], min_version, 4_001);
    assert_eq!(first_scan.len(), 1);
    let expected_progress = Progress {
        fragments_known: 1,
        fragments_total: total,
    };
    assert_eq!(
        decoder.receive(&first_scan[0]),
        Ok(Received::Partial(expected_progress))
    );

    // Blank and random-noise frames with no QR code yield no payload.
    let side = 240usize;
    let blank = vec![255u8; side * side];
    let blank_frame = Frame::new(&blank, side, side, side).unwrap();
    let blank_payloads = read(&blank_frame);
    assert!(blank_payloads.is_empty());

    let mut rng = Rng::new(4_002);
    let noise: Vec<u8> = (0..side * side)
        .map(|_| (rng.next_u64() & 0xff) as u8)
        .collect();
    let noise_frame = Frame::new(&noise, side, side, side).unwrap();
    let noise_payloads = read(&noise_frame);
    assert!(noise_payloads.is_empty());

    for raw in blank_payloads.into_iter().chain(noise_payloads) {
        let _ = decoder.receive(&raw);
    }

    // Re-feeding part 0 confirms progress stayed at 1 known fragment.
    assert_eq!(
        decoder.receive(&first_scan[0]),
        Ok(Received::Partial(expected_progress))
    );

    // Remaining parts finish the message cleanly.
    let mut completed = None;
    for (idx, part) in parts.iter().enumerate().skip(1) {
        let (_, scanned) = encode_and_scan(part, min_version, 4_010 + idx as u64);
        assert_eq!(scanned.len(), 1);
        if let Received::Complete(message) = decoder.receive(&scanned[0]).unwrap() {
            completed = Some(message);
        }
    }
    assert_eq!(
        completed,
        Some(UrMessage {
            ur_type: UrType::FrostEnvelope,
            payload,
        })
    );
}
