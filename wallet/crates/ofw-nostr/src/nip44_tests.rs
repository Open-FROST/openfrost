use crate::{fixtures::*, nip44::*};
use ofw_codec::{base64, hex};
use ofw_json::Value;
use sha2::{Digest, Sha256};

fn group(validity: &str) -> Value {
    let root = json(include_bytes!("../tests/nip44.vectors.json"));
    field(field(&root, "v2"), validity).clone()
}

#[test]
fn conversation_vectors() {
    for entry in values(field(&group("valid"), "get_conversation_key")) {
        let key = ConversationKey::ecdh(&bytes(entry, "sec1"), &bytes(entry, "pub2")).unwrap();
        assert_eq!(
            hex::encode(key.0.as_bytes()),
            string(entry, "conversation_key")
        );
        assert_eq!(format!("{key:#?}"), "ConversationKey(..)");
    }
    for entry in values(field(&group("invalid"), "get_conversation_key")) {
        assert!(ConversationKey::ecdh(&bytes(entry, "sec1"), &bytes(entry, "pub2")).is_err());
    }
}

fn key(entry: &Value) -> ConversationKey {
    ConversationKey::from_bytes(&bytes(entry, "conversation_key"))
}

#[test]
fn message_key_vectors() {
    let valid = group("valid");
    let entry = field(&valid, "get_message_keys");
    for case in values(field(entry, "keys")) {
        let keys = key(entry).expand(&bytes::<32>(case, "nonce")).unwrap();
        let expected = ["chacha_key", "chacha_nonce", "hmac_key"]
            .map(|n| string(case, n))
            .concat();
        assert_eq!(hex::encode(keys.as_bytes()), expected);
        assert_eq!(format!("{keys:?}"), "Secret(..)");
    }
}

#[test]
fn padding_vectors() {
    for pair in values(field(&group("valid"), "calc_padded_len")) {
        let pair = values(pair);
        assert_eq!(padded_len(count(&pair[0])), count(&pair[1]));
    }
}

fn encrypt(entry: &Value, msg: &str) -> String {
    let nonce = bytes::<32>(entry, "nonce");
    let key = key(entry);
    let payload = key
        .encrypt(msg.as_bytes(), &mut |dest| {
            dest.copy_from_slice(&nonce);
            Ok(())
        })
        .unwrap();
    let encoded = base64::encode(&payload);
    assert_eq!(
        key.decrypt_text(&encoded).unwrap().as_bytes(),
        msg.as_bytes()
    );
    encoded
}

#[test]
fn short_vectors() {
    for case in values(field(&group("valid"), "encrypt_decrypt")) {
        let pair = secp256k1::Keypair::from_seckey_slice(
            &secp256k1::Secp256k1::new(),
            &bytes::<32>(case, "sec2"),
        )
        .unwrap();
        let peer = pair.x_only_public_key().0.serialize();
        let shared = ConversationKey::ecdh(&bytes(case, "sec1"), &peer).unwrap();
        assert_eq!(shared.0.as_bytes(), key(case).0.as_bytes());
        assert_eq!(
            encrypt(case, string(case, "plaintext")),
            string(case, "payload")
        );
    }
}

#[test]
fn long_vectors() {
    for case in values(field(&group("valid"), "encrypt_decrypt_long_msg")) {
        let plain = string(case, "pattern").repeat(count(field(case, "repeat")));
        let encoded = encrypt(case, &plain);
        assert_eq!(
            hex::encode(&Sha256::digest(plain)),
            string(case, "plaintext_sha256")
        );
        assert_eq!(
            hex::encode(&Sha256::digest(encoded)),
            string(case, "payload_sha256")
        );
    }
}

#[test]
fn invalid_vectors() {
    let invalid = group("invalid");
    for case in values(field(&invalid, "decrypt")) {
        let note = string(case, "note");
        let expected = if note.starts_with("unknown encryption version") {
            Error::UnsupportedVersion
        } else if note.starts_with("invalid payload length") {
            Error::Limit
        } else {
            Error::Payload
        };
        assert_eq!(
            key(case).decrypt_text(string(case, "payload")).unwrap_err(),
            expected,
            "{note}"
        );
    }
    let key = ConversationKey::from_bytes(&[0; 32]);
    for len in values(field(&invalid, "encrypt_msg_lengths")) {
        assert!(key
            .encrypt(&vec![0; count(len)], &mut |_| panic!("length before RNG"))
            .is_err());
    }
}

#[test]
fn raw_invites_are_binary_and_the_version_is_mandatory() {
    let key = ConversationKey::from_bytes(&[7; 32]);
    assert!(key
        .encrypt(b"x", &mut |_| Err(std::io::ErrorKind::Other.into()))
        .is_err());
    let mut raw = key.encrypt(&[255; 16], &mut |_| Ok(())).unwrap();
    assert_eq!(raw.len(), 99);
    assert_eq!(key.decrypt(&raw).unwrap().as_bytes(), &[255; 16]);
    assert!(key.decrypt_text(&base64::encode(&raw)).is_err());
    raw[0] = 1;
    assert!(key.decrypt(&raw).is_err());
}

#[test]
fn nonzero_padding_fails_even_at_the_expected_length() {
    let mut data = [0; LENGTH + BLOCK];
    data[..LENGTH].copy_from_slice(&1u16.to_be_bytes());
    data[LENGTH] = b'x';
    assert_eq!(unpad(&data).unwrap().as_bytes(), b"x");
    for index in LENGTH + 1..data.len() {
        data[index] = 1;
        assert_eq!(unpad(&data).unwrap_err(), Error::Payload);
        data[index] = 0;
    }
}

#[test]
fn text_size_and_version_errors_are_distinct() {
    let key = ConversationKey::from_bytes(&[0; 32]);
    assert_eq!(key.decrypt_text("Ag==").unwrap_err(), Error::Limit);
    assert_eq!(
        key.decrypt_text("#").unwrap_err(),
        Error::UnsupportedVersion
    );
    assert_eq!(
        key.decrypt(&[1; 99]).unwrap_err(),
        Error::UnsupportedVersion
    );
}
