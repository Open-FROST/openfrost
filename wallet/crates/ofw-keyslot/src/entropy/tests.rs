use std::collections::BTreeSet;

use rand_core::RngCore;

use super::{
    draw_array, draw_secret, Draw, EntropyError, EphemeralRng, ID_DRAW_LEN, SECRET_DRAW_LEN,
};
use crate::fakes::ScriptedEntropy;

const REGISTRY: [(Draw, &str, usize); 9] = [
    (
        Draw::StoreId,
        "openfrost/keyslot/v1/draw/store-id",
        ID_DRAW_LEN,
    ),
    (
        Draw::SenderKey,
        "openfrost/keyslot/v1/draw/sender-key",
        SECRET_DRAW_LEN,
    ),
    (
        Draw::MasterKey,
        "openfrost/keyslot/v1/draw/master-key",
        SECRET_DRAW_LEN,
    ),
    (
        Draw::BindingId,
        "openfrost/keyslot/v1/draw/binding-id",
        ID_DRAW_LEN,
    ),
    (
        Draw::SlotId,
        "openfrost/keyslot/v1/draw/slot-id",
        ID_DRAW_LEN,
    ),
    (
        Draw::FactorSalt,
        "openfrost/keyslot/v1/draw/factor-salt",
        SECRET_DRAW_LEN,
    ),
    (
        Draw::KeychainSecret,
        "openfrost/keyslot/v1/draw/keychain-secret",
        SECRET_DRAW_LEN,
    ),
    (
        Draw::SlotSetR,
        "openfrost/keyslot/v1/draw/slot-set-r",
        SECRET_DRAW_LEN,
    ),
    (
        Draw::WrapEphemeral,
        "openfrost/keyslot/v1/draw/wrap-ephemeral",
        SECRET_DRAW_LEN,
    ),
];

#[test]
fn draw_labels_and_lengths_match_registry() {
    assert_eq!(Draw::ALL.len(), REGISTRY.len());
    let mut unique_labels = BTreeSet::new();
    for (draw, (expected_draw, label, len)) in Draw::ALL.iter().zip(REGISTRY) {
        assert_eq!(*draw, expected_draw);
        assert_eq!(draw.label(), label);
        assert_eq!(draw.byte_len(), len);
        assert!(unique_labels.insert(label));
    }
}

#[test]
fn draw_helpers_forward_bytes_and_wipe_secret() {
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::StoreId, vec![0x11; ID_DRAW_LEN]);
    rng.queue(Draw::MasterKey, vec![0x22; SECRET_DRAW_LEN]);

    let id: [u8; ID_DRAW_LEN] = draw_array(&mut rng, Draw::StoreId).expect("store id draw");
    assert_eq!(id, [0x11; ID_DRAW_LEN]);

    let mut secret = draw_secret(&mut rng, Draw::MasterKey, SECRET_DRAW_LEN).expect("master draw");
    assert_eq!(secret.as_bytes(), &[0x22; SECRET_DRAW_LEN]);
    let hook = secret.record_on_drop();
    drop(secret);
    let snap = hook.lock().unwrap().take().expect("secret dropped");
    assert_eq!(snap.bytes, vec![0; SECRET_DRAW_LEN]);
}

#[test]
fn draw_helpers_forward_entropy_errors() {
    let mut rng = ScriptedEntropy::new();
    rng.fail_next();
    assert_eq!(
        draw_array::<ID_DRAW_LEN>(&mut rng, Draw::SlotId),
        Err(EntropyError)
    );
    rng.fail_next();
    assert_eq!(
        draw_secret(&mut rng, Draw::SenderKey, SECRET_DRAW_LEN).unwrap_err(),
        EntropyError
    );
    rng.fail_at(rng.log().len());
    assert_eq!(
        draw_array::<ID_DRAW_LEN>(&mut rng, Draw::BindingId),
        Err(EntropyError)
    );
    assert_eq!(rng.log().last(), Some(&(Draw::BindingId, ID_DRAW_LEN)));
}

#[test]
fn ephemeral_rng_fills_once_hides_debug_and_wipes() {
    let mut rng = ScriptedEntropy::new();
    rng.queue(Draw::WrapEphemeral, vec![0xA5; SECRET_DRAW_LEN]);
    let mut eph = EphemeralRng::draw(&mut rng).expect("ephemeral draw");

    let shown = format!("{eph:?}");
    assert_eq!(shown, "EphemeralRng(..)");
    assert!(!shown.contains("a5"));
    assert!(!shown.contains("165"));

    let hook = eph.record_on_drop();
    let mut out = [0u8; SECRET_DRAW_LEN];
    eph.fill_bytes(&mut out);
    assert_eq!(out, [0xA5; SECRET_DRAW_LEN]);

    drop(eph);
    let snap = hook
        .lock()
        .unwrap()
        .take()
        .expect("ephemeral secret dropped");
    assert_eq!(snap.bytes, vec![0; SECRET_DRAW_LEN]);
}

#[test]
#[should_panic(expected = "ephemeral RNG supports only one 32-byte fill")]
fn ephemeral_rng_panics_on_second_fill() {
    let mut rng = ScriptedEntropy::new();
    let mut eph = EphemeralRng::draw(&mut rng).expect("ephemeral draw");
    let mut out = [0u8; SECRET_DRAW_LEN];
    eph.fill_bytes(&mut out);
    eph.fill_bytes(&mut out);
}

#[test]
#[should_panic(expected = "ephemeral RNG supports only one 32-byte fill")]
fn ephemeral_rng_panics_on_wrong_length() {
    let mut rng = ScriptedEntropy::new();
    let mut eph = EphemeralRng::draw(&mut rng).expect("ephemeral draw");
    let mut out = [0u8; 16];
    eph.fill_bytes(&mut out);
}

#[test]
#[should_panic(expected = "ephemeral RNG supports only one 32-byte fill")]
fn ephemeral_rng_panics_on_next_u32() {
    let mut rng = ScriptedEntropy::new();
    let mut eph = EphemeralRng::draw(&mut rng).expect("ephemeral draw");
    let _ = eph.next_u32();
}

#[test]
#[should_panic(expected = "ephemeral RNG supports only one 32-byte fill")]
fn ephemeral_rng_panics_on_next_u64() {
    let mut rng = ScriptedEntropy::new();
    let mut eph = EphemeralRng::draw(&mut rng).expect("ephemeral draw");
    let _ = eph.next_u64();
}
