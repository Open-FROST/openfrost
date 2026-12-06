//! Integration tests verifying refusal of invalid multipart sequence headers, text/CBOR
//! disagreement, non-canonical part CBOR structures and message-length ceiling mismatches.

mod common_ur;

use common_ur::{forge_multipart_cbor, forge_multipart_ur};
use ofw_qr::ur::{UrDecoder, UrError, UrType, MAX_FRAGMENTS, MAX_PAYLOAD_LEN};

#[test]
fn invalid_text_seq_components_return_malformed() {
    let mut decoder = UrDecoder::new();
    let cbor = forge_multipart_cbor(1, 2, 20, 0x1234_5678, &[1; 10]);

    for bad_seq in [
        "0-2",
        "1-0",
        "01-2",
        "1-02",
        &format!("1-{}", MAX_FRAGMENTS + 1),
        "4294967296-2",
        "+1-2",
        "1-+2",
        "1-2-3",
        "1-",
        "-2",
        "a-2",
        "1-b",
    ] {
        let ur = forge_multipart_ur(UrType::FrostEnvelope, bad_seq, &cbor);
        assert_eq!(
            decoder.receive(ur.as_bytes()),
            Err(UrError::Malformed),
            "bad_seq={bad_seq:?}"
        );
    }
}

#[test]
fn text_seq_and_cbor_seq_disagreement_returns_malformed() {
    let mut decoder = UrDecoder::new();

    let mismatch_num = forge_multipart_ur(
        UrType::FrostEnvelope,
        "1-2",
        &forge_multipart_cbor(2, 2, 20, 0x1234_5678, &[1; 10]),
    );
    assert_eq!(
        decoder.receive(mismatch_num.as_bytes()),
        Err(UrError::Malformed)
    );

    let mismatch_len = forge_multipart_ur(
        UrType::FrostEnvelope,
        "1-2",
        &forge_multipart_cbor(1, 3, 30, 0x1234_5678, &[1; 10]),
    );
    assert_eq!(
        decoder.receive(mismatch_len.as_bytes()),
        Err(UrError::Malformed)
    );
}

#[test]
fn malformed_part_cbor_structures_return_malformed() {
    let mut decoder = UrDecoder::new();

    // Array length != 5 (4 elements and 6 elements).
    let arr4 = [0x84, 1, 2, 20, 1];
    let arr6 = [0x86, 1, 2, 20, 1, 0x41, 0xaa, 0x00];
    // Indefinite-length array (0x9f ... 0xff).
    let indef_arr = [0x9f, 1, 2, 20, 1, 0x41, 0xaa, 0xff];
    // Non-canonical integer (1 encoded with 1-byte uint8 header 0x18 0x01).
    let non_canon_u8 = [
        0x85, 0x18, 0x01, 2, 20, 1, 0x4a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    // Non-canonical integer (24 encoded with uint16 header 0x19 0x00 0x18).
    let non_canon_u16 = [
        0x85, 1, 2, 0x19, 0x00, 0x18, 1, 0x4c, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    // Non-canonical integer (256 encoded with uint32 header 0x1a 0x00 0x00 0x01 0x00).
    let non_canon_u32 = [
        0x85, 1, 2, 20, 0x1a, 0x00, 0x00, 0x01, 0x00, 0x4a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    // 64-bit integer header (0x1b) even for a small value.
    let u64_int = [
        0x85, 0x1b, 0, 0, 0, 0, 0, 0, 0, 1, 2, 20, 1, 0x4a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    // Indefinite-length byte string for `data` (0x5f ... 0xff).
    let indef_data = [
        0x85, 1, 2, 20, 1, 0x5f, 0x4a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff,
    ];
    // Non-bytes `data` (text string major type 3: 0x6a).
    let text_data = [
        0x85, 1, 2, 20, 1, 0x6a, b'a', b'b', b'c', b'd', b'e', b'f', b'g', b'h', b'i', b'j',
    ];
    // Empty `data` byte string (0x40).
    let empty_data = [0x85, 1, 2, 20, 1, 0x40];
    // Trailing CBOR byte after valid part.
    let mut trailing = forge_multipart_cbor(1, 2, 20, 1, &[0; 10]);
    trailing.push(0x00);

    for bad_cbor in [
        arr4.as_slice(),
        &arr6,
        &indef_arr,
        &non_canon_u8,
        &non_canon_u16,
        &non_canon_u32,
        &u64_int,
        &indef_data,
        &text_data,
        &empty_data,
        &trailing,
    ] {
        let ur = forge_multipart_ur(UrType::CryptoPsbt, "1-2", bad_cbor);
        assert_eq!(
            decoder.receive(ur.as_bytes()),
            Err(UrError::Malformed),
            "bad_cbor={bad_cbor:02x?}"
        );
    }
}

#[test]
fn invalid_message_len_and_ceiling_mismatch_return_malformed() {
    let mut decoder = UrDecoder::new();

    // messageLen == 0.
    let zero_msg = forge_multipart_ur(
        UrType::FrostEnvelope,
        "1-1",
        &forge_multipart_cbor(1, 1, 0, 0, &[1; 10]),
    );
    assert_eq!(
        decoder.receive(zero_msg.as_bytes()),
        Err(UrError::Malformed)
    );

    // messageLen == MAX_PAYLOAD_LEN + 6 (one past MAX_PAYLOAD_LEN + 5).
    let over_msg_len = (MAX_PAYLOAD_LEN + 6) as u32;
    let over_msg = forge_multipart_ur(
        UrType::FrostEnvelope,
        "1-200",
        &forge_multipart_cbor(1, 200, over_msg_len, 0x1234, &[0; 328]),
    );
    assert_eq!(
        decoder.receive(over_msg.as_bytes()),
        Err(UrError::Malformed)
    );

    // seqLen != ceil(messageLen / data.len()): ceil(100 / 50) == 2, not 3.
    let wrong_ceil = forge_multipart_ur(
        UrType::FrostEnvelope,
        "1-3",
        &forge_multipart_cbor(1, 3, 100, 0x1234, &[0; 50]),
    );
    assert_eq!(
        decoder.receive(wrong_ceil.as_bytes()),
        Err(UrError::Malformed)
    );
}
