use super::{FidoPin, PinError, MAX_PIN_LEN, PIN_HASH_LEN};
use crate::wipe::test_hooks;

#[test]
fn accepts_printable_ascii_of_4_to_63_bytes() {
    assert!(FidoPin::from_bytes(b"1234").is_ok());
    assert!(FidoPin::from_bytes(b" ~a9").is_ok());
    assert!(FidoPin::from_bytes(&[b'x'; MAX_PIN_LEN]).is_ok());
}

#[test]
fn refuses_short_long_and_non_printable_pins() {
    assert_eq!(FidoPin::from_bytes(b"123").unwrap_err(), PinError::TooShort);
    assert_eq!(
        FidoPin::from_bytes(&[b'x'; MAX_PIN_LEN + 1]).unwrap_err(),
        PinError::TooLong
    );
    for byte in [0x00, 0x1f, 0x7f, 0x80, 0xff] {
        let mut pin = FidoPin::new();
        assert_eq!(pin.push(byte), Err(PinError::InvalidCharacter), "{byte:#x}");
        assert!(pin.is_empty());
    }
}

#[test]
fn hashes_as_left_16_bytes_of_sha256() {
    // SHA-256("1234") = 03ac6742 16f3e15c 761ee1a5 e255f067 9536...
    let pin = FidoPin::from_bytes(b"1234").unwrap();
    let hash = pin.left_hash().unwrap();
    assert_eq!(hash.len(), PIN_HASH_LEN);
    assert_eq!(
        ofw_codec::hex::encode(hash.as_bytes()),
        "03ac674216f3e15c761ee1a5e255f067"
    );
}

#[test]
fn refuses_to_hash_a_short_pin() {
    let mut pin = FidoPin::new();
    pin.push(b'1').unwrap();
    assert_eq!(pin.left_hash().unwrap_err(), PinError::TooShort);
}

#[test]
fn wipes_the_hash_state_and_hides_debug() {
    test_hooks::take();
    let pin = FidoPin::from_bytes(b"246810").unwrap();
    let mut hash = pin.left_hash().unwrap();
    assert_eq!(test_hooks::take(), vec![("PinSha256", true)]);
    let hook = hash.record_on_drop();
    drop(hash);
    let snapshot = hook.lock().unwrap().take().expect("the PIN hash dropped");
    assert_eq!(snapshot.bytes, vec![0; 16]);
    assert_eq!(format!("{pin:?}"), "FidoPin(..)");
}

#[test]
fn drop_and_clear_wipe_the_buffer() {
    let mut pin = FidoPin::from_bytes(b"97531").unwrap();
    pin.clear();
    assert!(pin.is_empty());
    pin.push(b'7').unwrap();
    let hook = pin.record_on_drop();
    drop(pin);
    let snap = hook.lock().unwrap().take().expect("dropped");
    assert_eq!(snap.bytes, vec![0; MAX_PIN_LEN]);
}
