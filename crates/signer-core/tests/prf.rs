use frostsnap_core::device::DevicePrf;
use signer_core::prf::{device_keypair, DeviceSecret};

fn secret(byte: u8) -> DeviceSecret {
    DeviceSecret::from_bytes([byte; 32])
}

#[test]
fn prf_is_deterministic_and_domain_separated() {
    let mut first = secret(1);
    let mut again = secret(1);
    let mut other = secret(2);

    assert_eq!(first.prf(&[b"abc"]), again.prf(&[b"abc"]));
    assert_ne!(first.prf(&[b"abc"]), first.prf(&[b"abd"]));
    assert_ne!(first.prf(&[b"abc"]), other.prf(&[b"abc"]));
    assert_eq!(
        first.prf(&[&b"ab"[..], b"c"]),
        first.prf(&[&b"a"[..], b"bc"]),
        "the PRF runs over the concatenated parts"
    );
    assert_ne!(
        first.prf_domain("share-encryption", b"x"),
        first.prf_domain("nonce-seed", b"x")
    );
}

/// HMAC-SHA256 with a 32-byte key, from RFC 4231 test case 2's message under our own key, checked
/// against an independent HMAC: the PRF is plain HMAC-SHA256 over the concatenated parts.
#[test]
fn prf_is_hmac_sha256_keyed_by_the_secret() {
    use hmac::{Hmac, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(&[7; 32]).unwrap();
    mac.update(b"what do ya want for nothing?");
    let expected: [u8; 32] = mac.finalize().into_bytes().into();

    assert_eq!(
        secret(7).prf(&[&b"what do ya want "[..], b"for nothing?"]),
        expected
    );
}

#[test]
fn keypair_is_stable_for_a_secret_and_differs_across_secrets() {
    let first = device_keypair(&secret(1));
    assert_eq!(first.public_key(), device_keypair(&secret(1)).public_key());
    assert_ne!(first.public_key(), device_keypair(&secret(2)).public_key());
}

#[test]
fn random_secrets_differ() {
    let mut rng = rand::rngs::OsRng;
    let a = device_keypair(&DeviceSecret::random(&mut rng));
    let b = device_keypair(&DeviceSecret::random(&mut rng));
    assert_ne!(a.public_key(), b.public_key());
}
