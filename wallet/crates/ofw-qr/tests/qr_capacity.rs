//! Capacity boundaries, version pinning, bounds safety and debug formatting for `ofw_qr::qr`.
//!
//! Capacity values follow ISO/IEC 18004:2015 Table 7 (version 40-L: 4,296 alphanumeric characters,
//! 2,953 bytes and 7,089 numeric digits).

use ofw_qr::qr::{EcLevel, QrCode, QrEncodeError, QUIET_ZONE};
use ofw_qr::ur::{UrEncoder, UrType};

#[test]
fn version_40_l_capacity_boundaries() {
    let max_alnum = vec![b'A'; 4_296];
    let code = QrCode::encode(&max_alnum, EcLevel::L, 1).unwrap();
    assert_eq!(code.version(), 40);
    assert_eq!(code.size(), 177);

    let over_alnum = vec![b'A'; 4_297];
    assert_eq!(
        QrCode::encode(&over_alnum, EcLevel::L, 1),
        Err(QrEncodeError::TooLong)
    );

    let max_bytes = vec![b'a'; 2_953];
    let code = QrCode::encode(&max_bytes, EcLevel::L, 1).unwrap();
    assert_eq!(code.version(), 40);

    let over_bytes = vec![b'a'; 2_954];
    assert_eq!(
        QrCode::encode(&over_bytes, EcLevel::L, 1),
        Err(QrEncodeError::TooLong)
    );

    let max_digits = vec![b'9'; 7_089];
    assert_eq!(
        QrCode::encode(&max_digits, EcLevel::L, 1)
            .unwrap()
            .version(),
        40
    );
    let over_digits = vec![b'9'; 7_090];
    assert_eq!(
        QrCode::encode(&over_digits, EcLevel::L, 1),
        Err(QrEncodeError::TooLong)
    );
}

#[test]
fn min_version_and_invalid_version_handling() {
    assert_eq!(
        QrCode::encode(b"HELLO", EcLevel::L, 0),
        Err(QrEncodeError::BadVersion)
    );
    assert_eq!(
        QrCode::encode(b"HELLO", EcLevel::L, 41),
        Err(QrEncodeError::BadVersion)
    );

    let pinned = QrCode::encode(b"HELLO", EcLevel::M, 7).unwrap();
    assert_eq!(pinned.version(), 7);
    assert_eq!(pinned.size(), 45);
    assert_eq!(QUIET_ZONE, 4);
}

#[test]
fn out_of_bounds_is_light_and_debug_omits_payload() {
    let secret_like = b"UR:FROST-ENVELOPE/SENSITIVE-MARKER";
    let code = QrCode::encode(secret_like, EcLevel::L, 1).unwrap();
    let size = code.size();
    assert!(!code.is_dark(size, 0));
    assert!(!code.is_dark(0, size));
    assert!(!code.is_dark(usize::MAX, usize::MAX));

    let dbg = format!("{code:?}");
    assert!(dbg.contains("version"));
    assert!(dbg.contains("ec_level"));
    assert!(dbg.contains("mask"));
    assert!(dbg.contains("size"));
    assert!(!dbg.contains("SENSITIVE"));
    assert!(!dbg.contains("modules"));
}

#[test]
fn animation_keeps_one_size_when_min_version_fits_longest_part() {
    let mut enc = UrEncoder::new(UrType::FrostEnvelope, &[b'A'; 35], 19).unwrap();
    let parts: Vec<String> = (0..10).map(|_| enc.next_part()).collect();
    // min_version is a floor: part 1 (90 chars) fits version 4-M, while part 10 (91 chars) grows.
    assert_eq!(
        QrCode::encode(parts[0].as_bytes(), EcLevel::M, 4)
            .unwrap()
            .version(),
        4
    );
    assert_eq!(
        QrCode::encode(parts[9].as_bytes(), EcLevel::M, 4)
            .unwrap()
            .version(),
        5
    );
    let fixed_version = parts
        .iter()
        .map(|part| {
            QrCode::encode(part.as_bytes(), EcLevel::M, 1)
                .unwrap()
                .version()
        })
        .max()
        .unwrap();
    assert_eq!(fixed_version, 5);
    for part in &parts {
        let code = QrCode::encode(part.as_bytes(), EcLevel::M, fixed_version).unwrap();
        assert_eq!(code.version(), fixed_version);
    }
}

#[test]
fn input_longer_than_any_version_fails_before_mode_detection() {
    // 7,089 numeric digits fill version 40-L, so no longer input fits any QR code. A 16 MiB input
    // then fails at once instead of after a per-byte mode scan.
    for len in [7_090usize, 16 << 20] {
        let result = QrCode::encode(&vec![b'Z'; len], EcLevel::L, 1);
        assert_eq!(result.unwrap_err(), QrEncodeError::TooLong, "length {len}");
    }
}
