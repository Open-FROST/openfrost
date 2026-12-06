//! These tests check both codecs against the test vectors in RFC 4648 section 10, and check that
//! decoding refuses every form the RFC doesn't allow, because the wallet decodes cookies and keys
//! with these codecs.

#![forbid(unsafe_code)]

use std::io;

use ofw_codec::{base64, hex, CodecError};

/// These are the base64 vectors from RFC 4648 section 10, as plain text and encoded.
const BASE64_VECTORS: [(&str, &str); 7] = [
    ("", ""),
    ("f", "Zg=="),
    ("fo", "Zm8="),
    ("foo", "Zm9v"),
    ("foob", "Zm9vYg=="),
    ("fooba", "Zm9vYmE="),
    ("foobar", "Zm9vYmFy"),
];

/// These are the base16 vectors from RFC 4648 section 10, which write hex in uppercase.
const HEX_VECTORS: [(&str, &str); 7] = [
    ("", ""),
    ("f", "66"),
    ("fo", "666F"),
    ("foo", "666F6F"),
    ("foob", "666F6F62"),
    ("fooba", "666F6F6261"),
    ("foobar", "666F6F626172"),
];

/// This is the base64 alphabet from RFC 4648 section 4, table 1.
const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// This is every byte value once, in order.
fn every_byte() -> Vec<u8> {
    (0..=u8::MAX).collect()
}

#[test]
fn base64_encodes_the_rfc_vectors() {
    for (plain, encoded) in BASE64_VECTORS {
        assert_eq!(
            base64::encode(plain.as_bytes()),
            encoded,
            "encoding {plain:?}"
        );
    }
}

#[test]
fn base64_encoded_len_matches_encode_and_checks_overflow() {
    const GROUP_BYTES: usize = 3;
    const GROUP_SYMBOLS: usize = 4;

    let bytes = every_byte();
    for len in 0..=bytes.len() {
        assert_eq!(
            base64::encoded_len(len),
            Some(base64::encode(&bytes[..len]).len()),
            "length {len}"
        );
    }
    // Each group of up to three input bytes encodes to four symbols. At most `usize::MAX / 4`
    // groups fit in `usize`, holding three bytes per group. One more input byte starts an extra
    // group whose four symbols overflow `usize`.
    let max_groups = usize::MAX / GROUP_SYMBOLS;
    let max_input = max_groups * GROUP_BYTES;
    assert_eq!(
        base64::encoded_len(max_input),
        Some(max_groups * GROUP_SYMBOLS)
    );
    assert_eq!(base64::encoded_len(max_input + 1), None);
    assert_eq!(base64::encoded_len(usize::MAX), None);
    assert_eq!(base64::encoded_len(usize::MAX - 2), None);
}

#[test]
fn base64_encode_into_matches_rfc_vectors_and_appends() {
    for (plain, encoded) in BASE64_VECTORS {
        let mut out = Vec::new();
        base64::encode_into(plain.as_bytes(), &mut out).expect("encoding into Vec succeeds");
        assert_eq!(out, encoded.as_bytes(), "encoding {plain:?}");
    }

    let mut header = b"Basic ".to_vec();
    base64::encode_into(b"Aladdin:open sesame", &mut header).expect("encoding appends");
    assert_eq!(header, b"Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
}

#[test]
fn base64_encode_into_fills_exact_fixed_slices_and_reports_short_buffers() {
    let bytes = every_byte();
    for end in 0..=bytes.len() {
        let plain = &bytes[..end];
        let needed = base64::encoded_len(plain.len()).expect("length fits usize");
        let mut storage = vec![0u8; needed];
        let mut slice = storage.as_mut_slice();
        base64::encode_into(plain, &mut slice).expect("exact slice holds the output");
        assert!(slice.is_empty(), "every byte of the slice was filled");
        assert_eq!(storage, base64::encode(plain).as_bytes());
    }

    let mut too_short = [0u8; 3];
    let mut slice = too_short.as_mut_slice();
    let error = base64::encode_into(b"f", &mut slice).expect_err("short slice fails");
    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
}

/// This writer fails on one chosen write by echoing the written bytes into a custom error.
struct EchoingFail {
    fail_on_call: usize,
    calls: usize,
    kind: io::ErrorKind,
}

impl io::Write for EchoingFail {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let call = self.calls;
        self.calls += 1;
        if call == self.fail_on_call {
            return Err(io::Error::new(
                self.kind,
                String::from_utf8_lossy(buf).into_owned(),
            ));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// This writer fails on write with a fixed OS error code.
struct RawOsFail(i32);

impl io::Write for RawOsFail {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::from_raw_os_error(self.0))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// This checks that `error` keeps `expected_kind` and leaks no forbidden text.
fn assert_stripped_io_error(error: &io::Error, expected_kind: io::ErrorKind, forbidden: &[&str]) {
    assert_eq!(error.kind(), expected_kind);
    let mut texts = vec![
        format!("{error:?}"),
        format!("{error:#?}"),
        error.to_string(),
    ];
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        texts.push(format!("{inner:?}"));
        texts.push(format!("{inner:#?}"));
        texts.push(inner.to_string());
        source = inner.source();
    }
    for text in &texts {
        for needle in forbidden {
            assert!(
                !text.contains(needle),
                "error text leaked {needle:?}: {text:?}"
            );
        }
    }
    assert!(error.get_ref().is_none(), "error kept a custom payload");
}

#[test]
fn base64_encode_into_drops_writer_error_payload_and_keeps_kind() {
    const FIRST_WRITE: usize = 0;
    const SECOND_WRITE: usize = 1;
    const INPUT: &[u8] = b"foobar";
    const SYMBOLS: [&str; 2] = ["Zm9v", "YmFy"];

    let cases = [
        (FIRST_WRITE, io::ErrorKind::BrokenPipe),
        (SECOND_WRITE, io::ErrorKind::Other),
    ];
    for (fail_on_call, kind) in cases {
        let mut writer = EchoingFail {
            fail_on_call,
            calls: 0,
            kind,
        };
        let error =
            base64::encode_into(INPUT, &mut writer).expect_err("echoing writer fails the write");
        assert_stripped_io_error(&error, kind, &SYMBOLS);
    }
}

#[test]
fn base64_encode_into_keeps_raw_os_error_code() {
    // EPERM is 1 on both macOS and Linux.
    const RAW_OS_CODE: i32 = 1;
    let expected = io::Error::from_raw_os_error(RAW_OS_CODE);
    let error = base64::encode_into(b"foo", &mut RawOsFail(RAW_OS_CODE))
        .expect_err("raw OS writer fails the write");
    assert_eq!(error.raw_os_error(), Some(RAW_OS_CODE));
    assert_eq!(error.kind(), expected.kind());
}

#[test]
fn base64_decodes_the_rfc_vectors() {
    for (plain, encoded) in BASE64_VECTORS {
        assert_eq!(
            base64::decode(encoded),
            Ok(plain.as_bytes().to_vec()),
            "decoding {encoded:?}"
        );
    }
}

#[test]
fn base64_refuses_whitespace() {
    assert_eq!(
        base64::decode("Zm9v\n"),
        Err(CodecError::InvalidChar { at: 4 })
    );
    assert_eq!(
        base64::decode(" Zm9v"),
        Err(CodecError::InvalidChar { at: 0 })
    );
    assert_eq!(
        base64::decode("Zm 9v"),
        Err(CodecError::InvalidChar { at: 2 })
    );
    assert_eq!(
        base64::decode("Zm9v\r\nYmFy"),
        Err(CodecError::InvalidChar { at: 4 })
    );
    assert_eq!(
        base64::decode("Zg==\t"),
        Err(CodecError::InvalidChar { at: 4 })
    );
}

#[test]
fn base64_refuses_characters_outside_the_standard_alphabet() {
    // The URL-safe alphabet swaps `+/` for `-_`, and the wallet never decodes the URL-safe form.
    assert_eq!(
        base64::decode("Zm9-"),
        Err(CodecError::InvalidChar { at: 3 })
    );
    assert_eq!(
        base64::decode("Zm9_"),
        Err(CodecError::InvalidChar { at: 3 })
    );
    assert_eq!(
        base64::decode("Zm9v\0"),
        Err(CodecError::InvalidChar { at: 4 })
    );
    // The offset counts bytes, and a character outside ASCII is refused at its first byte.
    assert_eq!(
        base64::decode("éZm9v"),
        Err(CodecError::InvalidChar { at: 0 })
    );
    assert_eq!(
        base64::decode("Zm9vé"),
        Err(CodecError::InvalidChar { at: 4 })
    );
}

#[test]
fn base64_checks_characters_then_padding_then_spare_bits() {
    assert_eq!(
        base64::decode("Zg\n"),
        Err(CodecError::InvalidChar { at: 2 })
    );
    assert_eq!(
        base64::decode("Zg==Zm9v!"),
        Err(CodecError::InvalidChar { at: 8 })
    );
    // Read as a symbol, the `!` would set spare bits.
    assert_eq!(
        base64::decode("Zh!="),
        Err(CodecError::InvalidChar { at: 2 })
    );
    // "Zh" sets spare bits too, but its padding is short.
    assert_eq!(base64::decode("Zh="), Err(CodecError::BadPadding));
}

#[test]
fn base64_refuses_short_padding() {
    assert_eq!(base64::decode("Zg="), Err(CodecError::BadPadding));
}

#[test]
fn base64_refuses_missing_padding() {
    assert_eq!(base64::decode("Zg"), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("Zm8"), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("Zm9vYg"), Err(CodecError::BadPadding));
}

#[test]
fn base64_refuses_extra_padding() {
    assert_eq!(base64::decode("Zg==="), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("Z==="), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("===="), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("Zm9v===="), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("Zm9v="), Err(CodecError::BadPadding));
}

#[test]
fn base64_refuses_padding_before_the_end() {
    assert_eq!(base64::decode("Zg==Zm9v"), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("Zm=v"), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("=Zm9"), Err(CodecError::BadPadding));
}

#[test]
fn base64_refuses_a_lone_symbol() {
    assert_eq!(base64::decode("Z"), Err(CodecError::BadPadding));
    assert_eq!(base64::decode("Zm9vY"), Err(CodecError::BadPadding));
}

#[test]
fn base64_refuses_nonzero_trailing_bits() {
    // "Zg==" is "f". "Zh==" sets one of the four bits after the byte.
    assert_eq!(base64::decode("Zh=="), Err(CodecError::NonZeroTrailingBits));
    assert_eq!(base64::decode("Zv=="), Err(CodecError::NonZeroTrailingBits));
    // "Zm8=" is "fo". "Zm9=" sets one of the two bits after the second byte.
    assert_eq!(base64::decode("Zm9="), Err(CodecError::NonZeroTrailingBits));
    assert_eq!(
        base64::decode("Zm9vYh=="),
        Err(CodecError::NonZeroTrailingBits)
    );
}

#[test]
fn base64_round_trips_every_byte_at_every_length() {
    let bytes = every_byte();
    for end in 0..=bytes.len() {
        let plain = &bytes[..end];
        let encoded = base64::encode(plain);
        assert_eq!(encoded.len(), plain.len().div_ceil(3) * 4);
        assert_eq!(base64::decode(&encoded).as_deref(), Ok(plain));
    }
}

#[test]
fn base64_decodes_exactly_one_text_for_each_padded_group() {
    // Every padded group of two or three symbols either decodes and encodes back to the same
    // text, or sets a spare bit. Each byte string then has exactly one padded text.
    let symbols: Vec<char> = ALPHABET.chars().collect();
    assert_eq!(symbols.len(), 64);
    let mut decoded = [0usize; 2];
    for &first in &symbols {
        for &second in &symbols {
            decoded[0] += canonical(&format!("{first}{second}=="));
            for &third in &symbols {
                decoded[1] += canonical(&format!("{first}{second}{third}="));
            }
        }
    }
    assert_eq!(decoded, [256, 256 * 256]);
}

/// This decodes one padded group and gives 1 when the group decodes, after it checks that the
/// bytes encode back to the same text. A group that doesn't decode must have set a spare bit.
fn canonical(text: &str) -> usize {
    match base64::decode(text) {
        Ok(bytes) => {
            assert_eq!(base64::encode(&bytes), text);
            1
        }
        Err(error) => {
            assert_eq!(error, CodecError::NonZeroTrailingBits, "decoding {text:?}");
            0
        }
    }
}

#[test]
fn base64_uses_the_standard_alphabet() {
    // Each group of three bytes below holds four symbol values in a row, so the bytes encode to
    // the whole alphabet in order.
    let values: Vec<u32> = (0..64).collect();
    let mut bytes = Vec::new();
    for group in values.chunks(4) {
        let bits = group.iter().fold(0, |bits, value| (bits << 6) | value);
        bytes.extend_from_slice(&u32::to_be_bytes(bits)[1..]);
    }
    assert_eq!(base64::encode(&bytes), ALPHABET);
    assert_eq!(base64::decode(ALPHABET), Ok(bytes));
    assert_eq!(base64::encode(&[0xfb, 0xff, 0xbf]), "+/+/");
    assert_eq!(base64::decode("+/+/"), Ok(vec![0xfb, 0xff, 0xbf]));
}

#[test]
fn hex_decodes_the_rfc_vectors_in_uppercase() {
    for (plain, encoded) in HEX_VECTORS {
        assert_eq!(
            hex::decode(encoded),
            Ok(plain.as_bytes().to_vec()),
            "decoding {encoded:?}"
        );
    }
}

#[test]
fn hex_encodes_in_lowercase() {
    for (plain, encoded) in HEX_VECTORS {
        assert_eq!(
            hex::encode(plain.as_bytes()),
            encoded.to_lowercase(),
            "encoding {plain:?}"
        );
    }
    assert_eq!(hex::encode(&[0xde, 0xad, 0xbe, 0xef]), "deadbeef");
}

#[test]
fn hex_decodes_mixed_case() {
    assert_eq!(hex::decode("DeadBEEF"), Ok(vec![0xde, 0xad, 0xbe, 0xef]));
}

#[test]
fn hex_refuses_a_character_outside_the_digits() {
    assert_eq!(hex::decode("0g"), Err(CodecError::InvalidChar { at: 1 }));
    assert_eq!(hex::decode("0x00"), Err(CodecError::InvalidChar { at: 1 }));
    assert_eq!(hex::decode(" 00"), Err(CodecError::InvalidChar { at: 0 }));
    assert_eq!(hex::decode("00\n"), Err(CodecError::InvalidChar { at: 2 }));
    assert_eq!(hex::decode("aé"), Err(CodecError::InvalidChar { at: 1 }));
}

#[test]
fn hex_refuses_odd_length() {
    assert_eq!(hex::decode("abc"), Err(CodecError::OddLength));
    assert_eq!(hex::decode("a"), Err(CodecError::OddLength));
}

#[test]
fn hex_names_a_bad_character_before_odd_length() {
    assert_eq!(hex::decode("abg"), Err(CodecError::InvalidChar { at: 2 }));
    assert_eq!(hex::decode("g"), Err(CodecError::InvalidChar { at: 0 }));
}

#[test]
fn hex_matches_std_formatting_for_every_byte() {
    for byte in every_byte() {
        let lower = format!("{byte:02x}");
        assert_eq!(hex::encode(&[byte]), lower);
        assert_eq!(hex::decode(&lower), Ok(vec![byte]), "decoding {lower:?}");
        let upper = format!("{byte:02X}");
        assert_eq!(hex::decode(&upper), Ok(vec![byte]), "decoding {upper:?}");
    }
}

#[test]
fn hex_round_trips_every_byte() {
    let bytes = every_byte();
    let encoded = hex::encode(&bytes);
    assert_eq!(encoded.len(), bytes.len() * 2);
    assert_eq!(encoded, encoded.to_lowercase());
    assert_eq!(hex::decode(&encoded), Ok(bytes.clone()));
    assert_eq!(hex::decode(&encoded.to_uppercase()), Ok(bytes));
}

#[test]
fn errors_explain_themselves() {
    assert_eq!(
        CodecError::InvalidChar { at: 4 }.to_string(),
        "the character at byte 4 isn't in the alphabet"
    );
    assert_eq!(
        CodecError::OddLength.to_string(),
        "hex needs an even number of digits"
    );
    assert_eq!(
        CodecError::BadPadding.to_string(),
        "the `=` padding is missing, too long or out of place"
    );
    assert_eq!(
        CodecError::NonZeroTrailingBits.to_string(),
        "the spare bits after the last byte aren't zero"
    );
}
