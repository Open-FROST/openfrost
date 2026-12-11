use hkdf::Hkdf;
use hpke::kem::{DhP256HkdfSha256, Kem};
use sha2::Sha256;

use super::{test_hooks, Wiped};

#[test]
fn wiped_drop_zeroes_plain_array_and_hides_debug() {
    test_hooks::clear();
    let mut guard = Wiped::<[u8; 48]>::new("TestArray");
    let slot = guard.put([0xCC; 48]);
    assert_eq!(slot[0], 0xCC);
    assert_eq!(format!("{guard:?}"), "Wiped(..)");
    drop(guard);

    let events = test_hooks::take();
    assert!(
        events
            .iter()
            .any(|event| event.kind == "TestArray" && event.len == 48 && event.all_zero),
        "expected wiped event for TestArray, got {events:?}"
    );
}

#[test]
fn wiped_holds_hkdf_and_hpke_public_key_and_zeroes_both() {
    test_hooks::clear();
    {
        let mut hk_guard = Wiped::new("Hkdf");
        let hk = hk_guard.put(Hkdf::<Sha256>::new(Some(b"salt"), b"secret-ikm"));
        let mut out = [0u8; 32];
        hk.expand(b"info", &mut out).expect("hkdf expand");
    }
    {
        let (_, pk) = DhP256HkdfSha256::derive_keypair(&[0x42; 32]);
        let mut pk_guard = Wiped::new("HpkePk");
        let _ = pk_guard.put(pk);
    }
    let events = test_hooks::take();
    assert!(events
        .iter()
        .any(|event| event.kind == "Hkdf" && event.len > 0 && event.all_zero));
    assert!(events
        .iter()
        .any(|event| event.kind == "HpkePk" && event.len > 0 && event.all_zero));
}
