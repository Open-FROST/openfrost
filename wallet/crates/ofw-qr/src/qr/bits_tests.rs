//! These unit tests check QR segment encoding, version selection and data padding.

use super::*;

#[test]
fn mode_selection_matches_iso_and_zxing() {
    assert_eq!(choose_mode(b"0123456789"), Mode::Numeric);
    assert_eq!(
        choose_mode(b"UR:FROST-ENVELOPE/1-5/ABCDEF"),
        Mode::Alphanumeric
    );
    assert_eq!(
        choose_mode(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:"),
        Mode::Alphanumeric
    );
    assert_eq!(choose_mode(b"hello"), Mode::Byte);
    assert_eq!(choose_mode(b""), Mode::Byte);
    assert_eq!(alnum_char(44), Some(b':'));
    assert_eq!(alnum_char(45), None);
}

#[test]
fn version_bounds_and_numeric_28_l_edge() {
    assert_eq!(
        pick_version(b"A", EcLevel::L, 0),
        Err(QrEncodeError::BadVersion)
    );
    assert_eq!(
        pick_version(b"A", EcLevel::L, 41),
        Err(QrEncodeError::BadVersion)
    );
    assert_eq!(
        pick_version(b"A", EcLevel::L, 7),
        Ok((7, Mode::Alphanumeric))
    );

    // ZXing `testBugInBitVectorNumBytes`: 3,518 digits need 11,745 bits > 1468*8 (v27-L),
    // so version 28-L must be chosen.
    let digits = vec![b'0'; 3_518];
    assert_eq!(
        pick_version(&digits, EcLevel::L, 1),
        Ok((28, Mode::Numeric))
    );
}

#[test]
fn version_40_l_table_7_capacity_bounds() {
    // ISO/IEC 18004 Table 7 maximum capacities at 40-L.
    assert_eq!(
        pick_version(&vec![b'A'; 4_296], EcLevel::L, 1),
        Ok((40, Mode::Alphanumeric))
    );
    assert_eq!(
        pick_version(&vec![b'A'; 4_297], EcLevel::L, 1),
        Err(QrEncodeError::TooLong)
    );
    assert_eq!(
        pick_version(&vec![b'a'; 2_953], EcLevel::L, 1),
        Ok((40, Mode::Byte))
    );
    assert_eq!(
        pick_version(&vec![b'a'; 2_954], EcLevel::L, 1),
        Err(QrEncodeError::TooLong)
    );
    assert_eq!(
        pick_version(&vec![b'9'; 7_089], EcLevel::L, 1),
        Ok((40, Mode::Numeric))
    );
    assert_eq!(
        pick_version(&vec![b'9'; 7_090], EcLevel::L, 1),
        Err(QrEncodeError::TooLong)
    );
}

#[test]
fn oversized_input_fails_before_the_mode_scan() {
    MODE_SCANS.with(|c| c.set(0));
    for len in [7_090usize, 16 << 20] {
        assert_eq!(
            pick_version(&vec![b'Z'; len], EcLevel::L, 1),
            Err(QrEncodeError::TooLong)
        );
    }
    assert_eq!(MODE_SCANS.with(std::cell::Cell::get), 0);
    assert_eq!(
        pick_version(&vec![b'9'; 7_089], EcLevel::L, 1),
        Ok((40, Mode::Numeric))
    );
    assert_eq!(MODE_SCANS.with(std::cell::Cell::get), 1);
}

// ISO/IEC 18004 Annex I data codewords for "01234567" at 1-M.
#[test]
fn annex_i_data_codewords() {
    let (v, mode) = pick_version(b"01234567", EcLevel::M, 1).unwrap();
    assert_eq!((v, mode), (1, Mode::Numeric));
    let bytes = encode_data_codewords(b"01234567", v, EcLevel::M, mode);
    assert_eq!(
        bytes,
        [
            0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
            0xEC, 0x11
        ]
    );
}
