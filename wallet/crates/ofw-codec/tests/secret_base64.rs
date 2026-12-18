#![forbid(unsafe_code)]

use ofw_codec::{base64, CodecError};

#[test]
fn secret_base64_decodes_every_tail_and_wipes_the_output() {
    let bytes: Vec<_> = (0..=u8::MAX).collect();
    for len in 0..=bytes.len() {
        let input = &bytes[..len];
        let mut secret = base64::decode_secret(&base64::encode(input)).unwrap();
        assert_eq!(secret.as_bytes(), input);
        assert_eq!(secret.capacity(), len);
        let hook = secret.record_on_drop();
        drop(secret);
        let snapshot = hook.lock().unwrap().take().unwrap();
        assert_eq!(snapshot.bytes, vec![0; len]);
    }
}

#[test]
fn secret_base64_rejects_noncanonical_endings() {
    use CodecError::{BadPadding, InvalidChar, NonZeroTrailingBits};
    for (input, error) in [
        ("Zg", BadPadding),
        ("Zg=", BadPadding),
        ("Z===", BadPadding),
        ("Zg==Zm8=", BadPadding),
        ("Zh==", NonZeroTrailingBits),
        ("Zm9=", NonZeroTrailingBits),
        ("Zm9vZh==", NonZeroTrailingBits),
        ("Zg==\n", InvalidChar { at: 4 }),
        ("-w==", InvalidChar { at: 0 }),
    ] {
        assert_eq!(base64::decode_secret(input).unwrap_err(), error);
    }
}
