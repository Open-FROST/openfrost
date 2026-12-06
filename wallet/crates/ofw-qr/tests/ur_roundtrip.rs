//! Integration tests covering round trips across all UR types, payload sizes and fragment limits,
//! encoder error bounds, Debug redaction and Display/Error implementations.

mod common_ur;

use common_ur::make_payload;
use ofw_qr::ur::{
    Progress, Received, UrDecoder, UrEncodeError, UrEncoder, UrError, UrMessage, UrType,
    MAX_FRAGMENTS, MAX_PAYLOAD_LEN, MIN_FRAGMENT_LEN,
};

const ALL_TYPES: [UrType; 3] = [UrType::FrostEnvelope, UrType::CryptoPsbt, UrType::Psbt];
const PAYLOAD_SIZES: [usize; 10] = [1, 9, 10, 11, 199, 200, 201, 1_000, 4_097, MAX_PAYLOAD_LEN];
const FRAGMENT_LENS: [usize; 4] = [10, 100, 200, 400];

fn cbor_len(payload_len: usize) -> usize {
    let header = match payload_len {
        0..=23 => 1,
        24..=255 => 2,
        256..=65_535 => 3,
        _ => 5,
    };
    payload_len + header
}

fn expected_fragment_count(payload_len: usize, max_fragment_len: usize) -> usize {
    let msg_len = cbor_len(payload_len);
    if msg_len <= max_fragment_len {
        return 1;
    }
    let max_count = msg_len / MIN_FRAGMENT_LEN;
    if max_count == 0 {
        return 1;
    }
    let mut frag_len = msg_len;
    for count in 1..=max_count {
        frag_len = msg_len.div_ceil(count);
        if frag_len <= max_fragment_len {
            break;
        }
    }
    msg_len.div_ceil(frag_len)
}

#[test]
fn round_trips_across_types_sizes_and_fragment_lengths() {
    for (type_idx, &ur_type) in ALL_TYPES.iter().enumerate() {
        for &payload_len in &PAYLOAD_SIZES {
            let payload = make_payload(payload_len, (type_idx as u8) + 1);
            for &max_frag in &FRAGMENT_LENS {
                let expected_count = expected_fragment_count(payload_len, max_frag);
                let result = UrEncoder::new(ur_type, &payload, max_frag);
                if expected_count > MAX_FRAGMENTS {
                    assert_eq!(
                        result.unwrap_err(),
                        UrEncodeError::TooManyFragments,
                        "type={ur_type:?} payload_len={payload_len} max_frag={max_frag}"
                    );
                    continue;
                }
                let mut encoder = result.unwrap();
                assert_eq!(encoder.fragment_count(), expected_count);
                assert_eq!(encoder.is_single_part(), expected_count == 1);

                let mut decoder = UrDecoder::new();
                let mut decoded = None;
                for step in 0..expected_count {
                    let part = encoder.next_part();
                    assert_eq!(part, part.to_ascii_uppercase());
                    match decoder.receive(part.as_bytes()).unwrap() {
                        Received::Complete(msg) => {
                            decoded = Some(msg);
                            break;
                        }
                        Received::Partial(progress) => {
                            assert_eq!(
                                progress,
                                Progress {
                                    fragments_known: step + 1,
                                    fragments_total: expected_count,
                                }
                            );
                        }
                    }
                }
                assert_eq!(
                    decoded,
                    Some(UrMessage {
                        ur_type,
                        payload: payload.clone(),
                    }),
                    "type={ur_type:?} payload_len={payload_len} max_frag={max_frag}"
                );
            }
        }
    }
}

#[test]
fn ur_type_names_match_wire_format() {
    assert_eq!(UrType::FrostEnvelope.name(), "frost-envelope");
    assert_eq!(UrType::CryptoPsbt.name(), "crypto-psbt");
    assert_eq!(UrType::Psbt.name(), "psbt");
}

#[test]
fn single_part_encoder_repeats_exact_same_text() {
    let payload = make_payload(20, 9);
    let mut encoder = UrEncoder::new(UrType::Psbt, &payload, 100).unwrap();
    assert!(encoder.is_single_part());
    assert_eq!(encoder.fragment_count(), 1);
    let first = encoder.next_part();
    assert!(first.starts_with("UR:PSBT/"));
    assert_eq!(first.matches('/').count(), 1);
    for _ in 0..5 {
        assert_eq!(encoder.next_part(), first);
    }
}

#[test]
fn encoder_errors_and_trait_impls() {
    assert_eq!(
        UrEncoder::new(UrType::FrostEnvelope, &[], 100).unwrap_err(),
        UrEncodeError::Empty
    );
    assert_eq!(
        UrEncoder::new(UrType::CryptoPsbt, &vec![0xab; MAX_PAYLOAD_LEN + 1], 400).unwrap_err(),
        UrEncodeError::TooLarge
    );
    assert_eq!(
        UrEncoder::new(UrType::Psbt, &[1, 2, 3], MIN_FRAGMENT_LEN - 1).unwrap_err(),
        UrEncodeError::FragmentTooShort
    );
    assert_eq!(
        UrEncoder::new(UrType::FrostEnvelope, &vec![0xcd; MAX_PAYLOAD_LEN], 10).unwrap_err(),
        UrEncodeError::TooManyFragments
    );

    let encode_errors = [
        UrEncodeError::Empty,
        UrEncodeError::TooLarge,
        UrEncodeError::FragmentTooShort,
        UrEncodeError::TooManyFragments,
    ];
    for err in encode_errors {
        let dyn_err: &dyn std::error::Error = &err;
        assert!(!dyn_err.to_string().is_empty());
    }
    let decode_errors = [
        UrError::TooLong,
        UrError::NotUr,
        UrError::UnknownType,
        UrError::Malformed,
        UrError::BadChecksum,
        UrError::OtherMessage,
    ];
    for err in decode_errors {
        let dyn_err: &dyn std::error::Error = &err;
        assert!(!dyn_err.to_string().is_empty());
    }
}

#[test]
fn debug_formatting_omits_payload_bytes() {
    let marker = b"SECRET_PAYLOAD_MARKER_XYZ123";
    let mut encoder = UrEncoder::new(UrType::FrostEnvelope, marker, 10).unwrap();
    let enc_debug = format!("{encoder:?}");
    assert!(enc_debug.contains("FrostEnvelope"));
    assert!(enc_debug.contains(&marker.len().to_string()));
    assert!(!enc_debug.contains("SECRET_PAYLOAD"));

    let mut decoder = UrDecoder::default();
    let part1 = encoder.next_part();
    let partial = decoder.receive(part1.as_bytes()).unwrap();
    let dec_debug = format!("{decoder:?}");
    assert!(dec_debug.contains("FrostEnvelope"));
    assert!(!dec_debug.contains("SECRET_PAYLOAD"));
    assert!(!format!("{partial:?}").contains("SECRET_PAYLOAD"));

    let msg = UrMessage {
        ur_type: UrType::CryptoPsbt,
        payload: marker.to_vec(),
    };
    let msg_debug = format!("{msg:?}");
    assert!(msg_debug.contains("CryptoPsbt"));
    assert!(msg_debug.contains(&marker.len().to_string()));
    assert!(!msg_debug.contains("SECRET_PAYLOAD"));
    let complete_debug = format!("{:?}", Received::Complete(msg));
    assert!(!complete_debug.contains("SECRET_PAYLOAD"));
}
