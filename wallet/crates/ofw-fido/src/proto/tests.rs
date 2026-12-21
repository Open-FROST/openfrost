use std::fs;
use std::path::{Path, PathBuf};

use super::{
    authenticate, draw_platform_key, PlatformKey, SharedSecret, IV_LEN, MAX_KEY_DRAWS, SHARED_LEN,
};
use crate::error::FidoError;
use crate::testing::{hex, public_key, ScriptedEntropy};
use crate::wipe::test_hooks;
use crate::Draw;

/// The order n of P-256's group, big-endian.
const ORDER: &str = "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551";

#[test]
fn shared_secret_is_two_hkdf_calls_over_z() {
    // vectors::primitives checks the bytes against the fixed vectors. This test checks the shape.
    let shared = SharedSecret::from_z(&[0x11; 32]);
    assert_eq!(shared.bytes().len(), SHARED_LEN);
    let (hmac_key, aes_key) = shared.bytes().split_at(32);
    assert_ne!(hmac_key, aes_key);
}

#[test]
fn encrypt_then_decrypt_returns_the_plaintext_after_a_drawn_iv() {
    let shared = SharedSecret::from_z(&[0x22; 32]);
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::FidoIv, vec![0x5a; IV_LEN]);
    let ciphertext = shared.encrypt(&[7u8; 32], &mut rng).unwrap();
    assert_eq!(ciphertext.len(), IV_LEN + 32);
    assert_eq!(&ciphertext[..IV_LEN], &[0x5a; IV_LEN]);
    assert_ne!(&ciphertext[IV_LEN..], &[7u8; 32]);
    let mut out = [0u8; 32];
    shared.decrypt(&ciphertext, &mut out, "test").unwrap();
    assert_eq!(out, [7u8; 32]);
    assert_eq!(rng.log(), &[(Draw::FidoIv, IV_LEN)]);
}

#[test]
fn encrypt_fails_closed_when_the_iv_draw_fails() {
    let shared = SharedSecret::from_z(&[0x22; 32]);
    let mut rng = ScriptedEntropy::new();
    rng.fail_next();
    assert_eq!(
        shared.encrypt(&[0u8; 16], &mut rng),
        Err(FidoError::Entropy)
    );
}

#[test]
fn decrypt_refuses_short_ragged_and_misfit_ciphertexts() {
    let shared = SharedSecret::from_z(&[0x33; 32]);
    let mut out = [0u8; 32];
    for len in [0usize, 15, 16, 47, 49, 64] {
        assert_eq!(
            shared.decrypt(&vec![0u8; len], &mut out, "field"),
            Err(FidoError::Malformed("field")),
            "{len}"
        );
    }
    let mut ragged = [0u8; 8];
    assert_eq!(
        shared.decrypt(&[0u8; 24], &mut ragged, "field"),
        Err(FidoError::Malformed("field"))
    );
}

#[test]
fn authenticate_uses_the_first_half_and_keeps_all_32_bytes() {
    let shared = SharedSecret::from_z(&[0x44; 32]);
    let mac = shared.authenticate(b"message");
    assert_eq!(mac, authenticate(&shared.bytes()[..32], b"message"));
    assert_ne!(mac, authenticate(&shared.bytes()[32..], b"message"));
    // RFC 4231 test case 2: key "Jefe", data "what do ya want for nothing?".
    assert_eq!(
        authenticate(b"Jefe", b"what do ya want for nothing?").to_vec(),
        hex("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")
    );
}

#[test]
fn platform_key_redraws_out_of_range_scalars() {
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::FidoKeyAgreement, vec![0; 32]);
    rng.queue(Draw::FidoKeyAgreement, hex(ORDER));
    rng.queue(Draw::FidoKeyAgreement, vec![0x01; 32]);
    let key = draw_platform_key(&mut rng).unwrap();
    // Both reads copy a test scalar out of the key. Each expectation proves its ban fires.
    #[expect(clippy::disallowed_methods)]
    let bytes = key.0.to_bytes();
    #[expect(clippy::disallowed_methods)]
    let primitive = key.0.as_scalar_primitive().to_bytes();
    assert_eq!(bytes.as_slice(), &[0x01; 32]);
    assert_eq!(primitive, bytes);
    assert_eq!(rng.log().len(), 3);
}

#[test]
fn platform_key_fails_closed_on_repeated_misses_or_entropy_failure() {
    let mut stuck = ScriptedEntropy::new();
    for _ in 0..MAX_KEY_DRAWS {
        stuck.queue(Draw::FidoKeyAgreement, vec![0xff; 32]);
    }
    // A platform key has no Debug, so each refusal reads as an Option.
    assert_eq!(
        draw_platform_key(&mut stuck).err(),
        Some(FidoError::Entropy)
    );
    assert_eq!(stuck.log().len(), MAX_KEY_DRAWS);

    let mut failing = ScriptedEntropy::new();
    failing.fail_next();
    assert_eq!(
        draw_platform_key(&mut failing).err(),
        Some(FidoError::Entropy)
    );
}

/// The modules that only tests build, by file or folder name.
const TEST_ONLY: [&str; 6] = [
    "testing",
    "testkey",
    "tests_flows",
    "tests_parts",
    "vectors",
    "tests",
];

/// Collects the source files under `dir` that ship, apart from `proto`'s own files.
fn shipping_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let stem = path.file_stem().unwrap().to_str().unwrap();
        if stem == "proto" || TEST_ONLY.contains(&stem) {
            continue;
        }
        if path.is_dir() {
            shipping_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

/// Only `proto` may reach the platform scalar, through `PlatformKey`'s private field. A
/// `compile_fail` doctest can't reach a crate-private type, and `trybuild` would be a new
/// dependency, so this test reads the source. The field must carry no visibility, and no shipping
/// module outside `proto` may name `SecretKey`.
#[test]
fn only_proto_can_reach_the_platform_scalar() {
    assert!(include_str!("mod.rs").contains("pub(crate) struct PlatformKey(SecretKey);"));
    let mut files = Vec::new();
    shipping_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(files.iter().any(|file| file.ends_with("src/exchange.rs")));
    for file in files {
        let source = fs::read_to_string(&file).unwrap();
        assert!(
            !source.contains("SecretKey"),
            "{} names SecretKey",
            file.display()
        );
    }
}

#[test]
fn both_sides_agree_and_the_guards_wipe() {
    let a = PlatformKey::fixed(&[0x0a; 32]);
    let b = PlatformKey::fixed(&[0x0b; 32]);
    test_hooks::take();
    let (ab, a_public) = SharedSecret::agree(&a, &public_key(&b.0));
    let (ba, b_public) = SharedSecret::agree(&b, &public_key(&a.0));
    assert_eq!(ab.bytes(), ba.bytes());
    // The guarded scalar gives the same public key as the library's own path.
    assert_eq!(a_public, public_key(&a.0));
    assert_eq!(b_public, public_key(&b.0));
    let events = test_hooks::take();
    let scalar_guards = events.iter().filter(|(label, _)| *label == "NonZeroScalar");
    assert_eq!(scalar_guards.count(), 2, "one scalar guard per agreement");
    // One guard holds the PRK and the keyed HKDF state that extract returns.
    assert!(events.contains(&("PrkAndHkdf", true)));
    assert!(events.iter().all(|(_, zero)| *zero));
}

#[test]
fn shared_secret_wipes_on_drop_and_hides_debug() {
    let mut shared = SharedSecret::from_z(&[0x55; 32]);
    assert_eq!(format!("{shared:?}"), "SharedSecret(..)");
    let hook = shared.record_on_drop();
    drop(shared);
    let snap = hook.lock().unwrap().take().expect("dropped");
    assert_eq!(snap.bytes, vec![0; SHARED_LEN]);
}

#[test]
fn the_mac_guard_wipes() {
    test_hooks::take();
    let _ = authenticate(&[9u8; 32], b"x");
    assert_eq!(test_hooks::take(), vec![("HmacSha256", true)]);
}
