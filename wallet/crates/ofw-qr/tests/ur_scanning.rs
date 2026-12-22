//! Public decoder state used to distinguish stray single parts from completion.
use ofw_qr::ur::{Received, UrDecoder, UrEncoder, UrMessage, UrType};

#[test]
fn reports_an_active_multipart_across_stray_single_parts() {
    let mut decoder = UrDecoder::new();
    let mut animation = UrEncoder::new(UrType::Psbt, &[42; 50], 32).unwrap();
    let mut single = UrEncoder::new(UrType::Psbt, b"one", 32).unwrap();
    assert!(!decoder.has_active());
    decoder.receive(animation.next_part().as_bytes()).unwrap();
    assert!(decoder.has_active());
    assert!(matches!(
        decoder.receive(single.next_part().as_bytes()),
        Ok(Received::Complete(_))
    ));
    assert!(decoder.has_active());
    decoder.receive(animation.next_part().as_bytes()).unwrap();
    assert!(!decoder.has_active());
}

#[test]
fn reply_identity_includes_both_type_and_content() {
    let message = |ur_type, byte| UrMessage {
        ur_type,
        payload: vec![byte],
    };
    let first = message(UrType::Psbt, 42).fingerprint();
    assert_eq!(first, message(UrType::Psbt, 42).fingerprint());
    assert_ne!(first, message(UrType::CryptoPsbt, 42).fingerprint());
    assert_ne!(first, message(UrType::Psbt, 43).fingerprint());
}
