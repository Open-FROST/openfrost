//! Unit tests for CRC-32, minimal Bytewords and the canonical CBOR subset.
//!
//! Vectors from Blockchain Commons' bc-ur, test/test.cpp, commit
//! 4479fb81b2350ae8bafa042a5572b9c64c2c32ca.

use super::bytewords::{decode_minimal, encode_minimal, push_minimal_upper};
use super::cbor::{decode_message_bytes, decode_part, encode_bytes, encode_part, RawPart};
use super::crc32::crc32;
use super::{UrError, MAX_PAYLOAD_LEN};

#[test]
fn test_crc32() {
    assert_eq!(crc32(b"Hello, world!"), 0xebe6_c6e6);
    assert_eq!(
        crc32(b"Hello, world!").to_be_bytes(),
        [0xeb, 0xe6, 0xc6, 0xe6]
    );
    assert_eq!(crc32(b"Wolf"), 0x598c_84dc);
    assert_eq!(crc32(b"Wolf").to_be_bytes(), [0x59, 0x8c, 0x84, 0xdc]);
}

#[test]
fn test_bytewords_1() {
    let input = [0u8, 1, 2, 128, 255];
    assert_eq!(encode_minimal(&input), "aeadaolazmjendeoti");
    assert_eq!(decode_minimal(b"aeadaolazmjendeoti"), Ok(input.to_vec()));

    let mut upper = String::new();
    push_minimal_upper(&mut upper, &input);
    assert_eq!(upper, "AEADAOLAZMJENDEOTI");

    // Bad checksum minimal string from bc-ur test_bytewords_1.
    assert_eq!(
        decode_minimal(b"aeadaolazojendeowf"),
        Err(UrError::BadChecksum)
    );

    // Too short, odd length and invalid word pairs return Malformed.
    assert_eq!(decode_minimal(b""), Err(UrError::Malformed));
    assert_eq!(decode_minimal(b"aeadaola"), Err(UrError::Malformed));
    assert_eq!(
        decode_minimal(b"aeadaolazmjendeot"),
        Err(UrError::Malformed)
    );
    assert_eq!(
        decode_minimal(b"xxadaolazmjendeoti"),
        Err(UrError::Malformed)
    );
}

#[test]
fn test_bytewords_2() {
    let input: [u8; 100] = [
        245, 215, 20, 198, 241, 235, 69, 59, 209, 205, 165, 18, 150, 158, 116, 135, 229, 212, 19,
        159, 17, 37, 239, 240, 253, 11, 109, 191, 37, 242, 38, 120, 223, 41, 156, 189, 242, 254,
        147, 204, 66, 163, 216, 175, 191, 72, 169, 54, 32, 60, 144, 230, 210, 137, 184, 197, 33,
        113, 88, 14, 157, 31, 177, 46, 1, 115, 205, 69, 225, 150, 65, 235, 58, 144, 65, 240, 133,
        69, 113, 247, 63, 53, 242, 165, 160, 144, 26, 13, 79, 237, 133, 71, 82, 69, 254, 165, 138,
        41, 85, 24,
    ];
    let encoded_minimal = concat!(
        "yktsbbswwnwmfefrttsnonbgmtnnjyltvwtybwne",
        "bydawswtzcbdjnrsdawzdsksurdtnsrywzzemusf",
        "fwottppersfdptencxfnmhvatdldroskcljshdba",
        "ntctpadmadjksnfevymtfpwmftmhfpwtlpfejsyl",
        "fhecwzonnbmhcybtgwwelpflgmfezeonledtgocs",
        "fzhycypf",
    );

    assert_eq!(encode_minimal(&input), encoded_minimal);
    assert_eq!(
        decode_minimal(encoded_minimal.as_bytes()),
        Ok(input.to_vec())
    );
}

#[test]
fn test_cbor_message_bytes_canonical() {
    for len in [1usize, 23, 24, 255, 256, 65_535, MAX_PAYLOAD_LEN] {
        let data = vec![0x5a; len];
        let encoded = encode_bytes(&data);
        let header_len = match len {
            1..=23 => 1,
            24..=255 => 2,
            256..=65_535 => 3,
            _ => 5,
        };
        assert_eq!(encoded.len(), len + header_len);
        assert_eq!(decode_message_bytes(&encoded), Ok(data));
    }

    // Empty byte string is rejected.
    assert_eq!(decode_message_bytes(&[0x40]), Err(UrError::Malformed));
    // Non-canonical lengths are rejected (1 byte encoded with 1-byte header, etc.).
    assert_eq!(
        decode_message_bytes(&[0x58, 0x01, 0xaa]),
        Err(UrError::Malformed)
    );
    assert_eq!(
        decode_message_bytes(&[0x59, 0x00, 0x01, 0xaa]),
        Err(UrError::Malformed)
    );
    assert_eq!(
        decode_message_bytes(&[0x5a, 0x00, 0x00, 0x00, 0x01, 0xaa]),
        Err(UrError::Malformed)
    );
    // Indefinite length, wrong major type, trailing byte and truncation are rejected.
    assert_eq!(
        decode_message_bytes(&[0x5f, 0x41, 0xaa, 0xff]),
        Err(UrError::Malformed)
    );
    assert_eq!(decode_message_bytes(&[0x61, b'a']), Err(UrError::Malformed));
    assert_eq!(
        decode_message_bytes(&[0x41, 0xaa, 0x00]),
        Err(UrError::Malformed)
    );
    assert_eq!(decode_message_bytes(&[0x42, 0xaa]), Err(UrError::Malformed));
}

#[test]
fn test_cbor_part_round_trip_and_refusal() {
    let part = RawPart {
        seq_num: 12,
        seq_len: 8,
        message_len: 100,
        checksum: 0x1234_5678,
        data: vec![1, 5, 3, 3, 5],
    };
    let encoded = encode_part(&part);
    assert_eq!(
        encoded,
        [0x85, 0x0c, 0x08, 0x18, 0x64, 0x1a, 0x12, 0x34, 0x56, 0x78, 0x45, 1, 5, 3, 3, 5,]
    );
    assert_eq!(decode_part(&encoded), Ok(part));

    // Wrong array header, non-canonical integer, empty data and trailing byte are rejected.
    assert_eq!(decode_part(&[0x84, 1, 1, 1, 1]), Err(UrError::Malformed));
    assert_eq!(
        decode_part(&[0x85, 0x18, 0x01, 1, 1, 1, 0x41, 0xaa]),
        Err(UrError::Malformed)
    );
    assert_eq!(
        decode_part(&[0x85, 1, 1, 1, 1, 0x40]),
        Err(UrError::Malformed)
    );
    assert_eq!(
        decode_part(&[0x85, 1, 1, 1, 1, 0x41, 0xaa, 0x00]),
        Err(UrError::Malformed)
    );
}

#[test]
fn test_internal_part_debug_omits_data_bytes() {
    use super::fountain_encoder::FountainPart;

    let raw = RawPart {
        seq_num: 1,
        seq_len: 2,
        message_len: 40,
        checksum: 0x0102_0304,
        data: vec![222, 173, 190, 239],
    };
    let raw_dbg = format!("{raw:?}");
    assert!(raw_dbg.contains("data_len: 4"), "raw_dbg={raw_dbg}");
    assert!(!raw_dbg.contains("222") && !raw_dbg.contains("173"));

    let fountain = FountainPart {
        seq_num: 1,
        seq_len: 2,
        message_len: 40,
        checksum: 0x0102_0304,
        data: vec![222, 173, 190, 239],
    };
    let fountain_dbg = format!("{fountain:?}");
    assert!(
        fountain_dbg.contains("data_len: 4"),
        "fountain_dbg={fountain_dbg}"
    );
    assert!(!fountain_dbg.contains("222") && !fountain_dbg.contains("173"));
}
