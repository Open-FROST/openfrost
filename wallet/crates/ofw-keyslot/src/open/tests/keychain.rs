use super::*;
use crate::keychain::fake::Items;

#[test]
fn keychain_factor_passes_the_preflight_before_checking_disk() {
    let (world, mut items) = (FakeWorld::new(), Items::default());
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"desktop-pass-1").unwrap();
    let (kr, slot_id, _) = build_desktop_keyring(&mut rng, &pwd, 3);
    let kr = replace_single_factor(&kr, FactorKind::Keychain, FactorParams::None);
    let err = items
        .run(&world, |env| {
            Store::open(env, &kr, slot_id, &Inputs::default(), MissingFloor::Accept)
        })
        .unwrap_err();
    // Even a keychain-only slot must check disk before asking for the secret.
    assert_eq!(err, OpenError::KeyringChanged);
    assert!(items.reads.is_empty());
}

#[test]
fn keychain_factor_has_a_separate_secret_draw() {
    let draw = crate::Draw::ALL
        .iter()
        .find(|d| d.label() == "openfrost/keyslot/v1/draw/keychain-secret");
    assert_eq!(draw.map(|d| d.byte_len()), Some(crate::keys::KEY_LEN));
}
