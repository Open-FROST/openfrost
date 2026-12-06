//! Integration tests verifying refusal precedence and exact `UrError` variants for framing,
//! length caps, scheme, path components, UR types and minimal Bytewords.

mod common_ur;

use common_ur::{cbor_bytes, encode_bytewords_minimal, forge_single_ur, make_payload};
use ofw_qr::ur::{Progress, Received, UrDecoder, UrEncoder, UrError, UrType, MAX_PART_LEN};

#[test]
fn length_limit_runs_first_before_ascii_scheme_or_type_checks() {
    let mut decoder = UrDecoder::new();

    // Non-ASCII bytes over MAX_PART_LEN still return TooLong, not NotUr.
    let over_non_ascii = vec![0xffu8; MAX_PART_LEN + 1];
    assert_eq!(decoder.receive(&over_non_ascii), Err(UrError::TooLong));

    // Plain ASCII without `ur:` over MAX_PART_LEN still returns TooLong, not NotUr.
    let over_plain = vec![b'x'; MAX_PART_LEN + 1];
    assert_eq!(decoder.receive(&over_plain), Err(UrError::TooLong));

    // Whitespace-padded valid UR over MAX_PART_LEN returns TooLong.
    let mut enc = UrEncoder::new(UrType::FrostEnvelope, b"hello", 100).unwrap();
    let valid = enc.next_part();
    let padded = format!("{}{valid}", " ".repeat(MAX_PART_LEN));
    assert!(padded.len() > MAX_PART_LEN);
    assert_eq!(decoder.receive(padded.as_bytes()), Err(UrError::TooLong));

    // Unknown type over MAX_PART_LEN returns TooLong, not UnknownType.
    let over_unknown = format!("ur:{}/aa", "a".repeat(MAX_PART_LEN));
    assert_eq!(
        decoder.receive(over_unknown.as_bytes()),
        Err(UrError::TooLong)
    );
}

#[test]
fn non_ascii_and_missing_scheme_return_not_ur() {
    let mut decoder = UrDecoder::new();

    for input in [
        b"".as_slice(),
        b"u",
        b"ur",
        b"https://example.com",
        b" UR:PSBT/AAAA",
        b"bitcoin:bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
        b"\xff",
        "ur:psbt/éé".as_bytes(),
        "UR:FROST-ENVELOPE/💩".as_bytes(),
    ] {
        assert_eq!(
            decoder.receive(input),
            Err(UrError::NotUr),
            "input={input:?}"
        );
    }
}

#[test]
fn empty_and_extra_path_components_return_malformed() {
    let mut decoder = UrDecoder::new();

    for text in [
        "ur:",
        "ur:psbt",
        "ur:psbt/",
        "ur:/aeadaolazmjendeoti",
        "ur:psbt//aeadaolazmjendeoti",
        "ur:psbt/1-2/",
        "ur:psbt/1-2/aeadaolazmjendeoti/",
        "ur:psbt/1-2/aeadaolazmjendeoti/extra",
        "ur:unknown/1-2/aa/extra",
    ] {
        assert_eq!(
            decoder.receive(text.as_bytes()),
            Err(UrError::Malformed),
            "text={text:?}"
        );
    }
}

#[test]
fn bad_type_characters_and_unknown_types_return_exact_errors() {
    let mut decoder = UrDecoder::new();
    let body = encode_bytewords_minimal(&cbor_bytes(b"ok"));

    // Characters outside [a-z0-9-] return Malformed, not UnknownType.
    for bad_type in ["psbt_v2", "psbt.v2", "ps bt", "psbt!", "psbt+1"] {
        let text = format!("ur:{bad_type}/{body}");
        assert_eq!(
            decoder.receive(text.as_bytes()),
            Err(UrError::Malformed),
            "bad_type={bad_type:?}"
        );
    }

    // Valid UR type names outside the three supported types return UnknownType.
    for unknown in ["bytes", "seed", "crypto-hdkey", "envelope", "x-custom-1"] {
        let text = format!("ur:{unknown}/{body}");
        assert_eq!(
            decoder.receive(text.as_bytes()),
            Err(UrError::UnknownType),
            "unknown={unknown:?}"
        );
    }
}

#[test]
fn bytewords_malformed_and_bad_checksum_refusals() {
    let mut decoder = UrDecoder::new();

    // Too short (4 bytes = 8 letters, needs at least 5 bytes).
    assert_eq!(
        decoder.receive(b"UR:PSBT/AEADAOAX"),
        Err(UrError::Malformed)
    );
    // Odd length.
    let valid = forge_single_ur(UrType::Psbt, &cbor_bytes(b"hello"));
    let odd = &valid[..valid.len() - 1];
    assert_eq!(decoder.receive(odd.as_bytes()), Err(UrError::Malformed));
    // Unknown byteword pair (`xx` is not a valid byteword).
    let mut unknown_pair = valid.clone();
    unknown_pair.replace_range(8..10, "XX");
    assert_eq!(
        decoder.receive(unknown_pair.as_bytes()),
        Err(UrError::Malformed)
    );
    // Non-letter character in bytewords.
    let mut digit_pair = valid.clone();
    digit_pair.replace_range(8..10, "12");
    assert_eq!(
        decoder.receive(digit_pair.as_bytes()),
        Err(UrError::Malformed)
    );

    // Valid bytewords with flipped final word triggers BadChecksum.
    let mut bad_crc = valid.clone();
    let last_pair = &valid[valid.len() - 2..];
    let replacement = if last_pair == "AE" { "AD" } else { "AE" };
    bad_crc.replace_range(valid.len() - 2.., replacement);
    assert_eq!(
        decoder.receive(bad_crc.as_bytes()),
        Err(UrError::BadChecksum)
    );
}

#[test]
fn invalid_parts_never_alter_in_progress_decoder_state() {
    let payload = make_payload(400, 88);
    let mut enc = UrEncoder::new(UrType::FrostEnvelope, &payload, 100).unwrap();
    let parts: Vec<String> = (0..enc.fragment_count()).map(|_| enc.next_part()).collect();

    let mut decoder = UrDecoder::new();
    assert_eq!(
        decoder.receive(parts[0].as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            fragments_total: parts.len(),
        }))
    );

    // Feed one failure of every UrError kind while multipart decode is active.
    assert_eq!(
        decoder.receive(&vec![b'A'; MAX_PART_LEN + 1]),
        Err(UrError::TooLong)
    );
    assert_eq!(decoder.receive(b"not a ur"), Err(UrError::NotUr));
    assert_eq!(
        decoder.receive(b"ur:seed/aeadaolazmjendeoti"),
        Err(UrError::UnknownType)
    );
    assert_eq!(
        decoder.receive(b"ur:frost-envelope/0-2/aeadaolazmjendeoti"),
        Err(UrError::Malformed)
    );
    assert_eq!(
        decoder.receive(b"ur:frost-envelope/aeadaolazojendeowf"),
        Err(UrError::BadChecksum)
    );

    // Remaining parts finish cleanly, proving buffered fragment 0 was preserved.
    let mut completed = None;
    for part in &parts[1..] {
        if let Received::Complete(msg) = decoder.receive(part.as_bytes()).unwrap() {
            completed = Some(msg);
        }
    }
    assert_eq!(completed.map(|m| m.payload), Some(payload));
}
