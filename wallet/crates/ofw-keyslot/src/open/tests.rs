use super::tests_helpers::{build_desktop_keyring, build_phone_keyring};
use super::{open_with_outputs, Inputs, MissingFloor, OpenError};
use crate::derive::derive_sender_keypair;
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{
    FactorEntry, FactorKind, FactorParams, FidoUv, FormatError, Keyring, PasswordParams, Platform,
    SecurityKeyParams, TRANSPORT_USB,
};
use crate::hardware::binding::BindingKey;
use crate::keys::{FactorOutput, Salt};
use crate::password::{derive_password_output, Password};
use crate::platform::{factor_alias, state_dir_name, KeyError, KeyRole};
use crate::store::{start, Start, StartError, Store};

#[test]
fn start_cleans_creation_leftovers_and_preserves_non_keyslot_aliases() {
    let world = FakeWorld::new();
    {
        let mut inner = world.0.borrow_mut();
        inner.volatile_temp = Some(b"stale-tmp".to_vec());
        inner.durable_temp = Some(b"stale-tmp".to_vec());
    }
    world.insert_dummy_state(&state_dir_name(1));
    world.insert_alias(
        "openfrost.bind.00000000000000000000000000000001",
        KeyRole::Binding,
    );
    world.insert_alias(
        "openfrost.ks.00000000000000000000000000000001.01.0000000000000001",
        KeyRole::PhonePin,
    );
    world.insert_alias("openfrost.entropy", KeyRole::Binding);
    world.insert_alias("openfrost.probe", KeyRole::Binding);

    let res = world.with_env(false, |env| start(env, Platform::Phone));
    assert_eq!(res, Ok(Start::Empty));

    let inner = world.0.borrow();
    assert!(inner.volatile_temp.is_none());
    assert!(inner.states.is_empty());
    assert!(inner.keystore.contains_key("openfrost.entropy"));
    assert!(inner.keystore.contains_key("openfrost.probe"));
    assert_eq!(inner.keystore.len(), 2);
}

#[test]
fn start_with_damaged_keyring_deletes_only_temp() {
    let world = FakeWorld::new();
    {
        let mut inner = world.0.borrow_mut();
        inner.volatile_keyring = Some(b"BAD!keyring".to_vec());
        inner.volatile_temp = Some(b"temp".to_vec());
    }
    world.insert_alias(
        "openfrost.bind.11111111111111111111111111111111",
        KeyRole::Binding,
    );
    let res = world.with_env(false, |env| start(env, Platform::Phone));
    assert_eq!(res, Err(StartError::Format(FormatError::BadMagic)));
    let inner = world.0.borrow();
    assert!(inner.volatile_temp.is_none());
    assert!(inner
        .keystore
        .contains_key("openfrost.bind.11111111111111111111111111111111"));
}

fn try_open_phone(
    world: &FakeWorld,
    kr: &Keyring,
    slot_id: crate::SlotId,
    pwd: &Password,
) -> Result<(Store, crate::Fresh), OpenError> {
    let inputs = Inputs {
        password: Some(pwd),
    };
    world.with_env(false, |env| {
        Store::open(env, kr, slot_id, &inputs, MissingFloor::Refuse)
    })
}

#[test]
fn phone_open_succeeds_and_rejects_wrong_password_or_wrong_key() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let good_pwd = Password::from_bytes(b"good-password-1").unwrap();
    let wrong_pwd = Password::from_bytes(b"wrong-password1").unwrap();
    let (kr, slot_id, expected_mk) = build_phone_keyring(&world, &mut rng, &good_pwd);

    let (store, fresh) = try_open_phone(&world, &kr, slot_id, &good_pwd).expect("phone open");
    assert!(bool::from(store.master_key().ct_eq(&expected_mk)));
    assert!(fresh.matches(&store));
    assert_eq!(format!("{store:?}"), "Store(..)");
    assert_eq!(
        try_open_phone(&world, &kr, slot_id, &wrong_pwd).unwrap_err(),
        OpenError::WrapFailed
    );

    let fp_alias = factor_alias(
        slot_id,
        FactorKind::Fingerprint,
        kr.slots()[0].entries[1].salt,
    );
    world.set_wrong_key(&fp_alias, true);
    assert_eq!(
        try_open_phone(&world, &kr, slot_id, &good_pwd).unwrap_err(),
        OpenError::WrapFailed
    );
}

const ALL_KEY_ERRORS: [KeyError; 5] = [
    KeyError::Cancelled,
    KeyError::Voided,
    KeyError::NotFound,
    KeyError::DeviceLocked,
    KeyError::Unavailable,
];

#[test]
fn phone_open_reports_voided_and_all_keystore_errors() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"good-password-1").unwrap();
    let (kr, slot_id, _) = build_phone_keyring(&world, &mut rng, &pwd);
    let fp = factor_alias(
        slot_id,
        FactorKind::Fingerprint,
        kr.slots()[0].entries[1].salt,
    );
    world.void_alias(&fp);
    assert_eq!(
        try_open_phone(&world, &kr, slot_id, &pwd).unwrap_err(),
        OpenError::FactorKey(KeyError::Voided)
    );
    for key_err in ALL_KEY_ERRORS {
        world.force_key_error(Some(key_err));
        assert_eq!(
            try_open_phone(&world, &kr, slot_id, &pwd).unwrap_err(),
            OpenError::FactorKey(key_err)
        );
    }
    world.force_key_error(None);
}

fn replace_single_factor(kr: &Keyring, kind: FactorKind, params: FactorParams) -> Keyring {
    let mut slot = kr.slots()[0].clone();
    slot.entries = vec![FactorEntry {
        kind,
        salt: Salt::new([0xaa; 32]),
        params,
    }];
    let bytes = Keyring::from_parts(
        kr.header().clone(),
        vec![slot],
        kr.sealed_slot_set().to_vec(),
    )
    .to_bytes();
    Keyring::parse(&bytes, Platform::Desktop).expect("parses")
}

fn hardware_factor_cases(pk: [u8; 65]) -> [(FactorKind, FactorParams); 2] {
    let fido = SecurityKeyParams {
        uv: FidoUv::Off,
        transports: TRANSPORT_USB,
        aaguid: [0; 16],
        credential_pk: pk,
        credential_id: vec![1, 2, 3],
    };
    [
        (FactorKind::SecurityKey, FactorParams::SecurityKey(fido)),
        (
            FactorKind::TouchId,
            FactorParams::TouchId { enclave_pk: pk },
        ),
    ]
}

#[test]
fn desktop_hardware_requires_adapter() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"desktop-pass-1").unwrap();
    let (kr, slot_id, _) = build_desktop_keyring(&mut rng, &pwd, 3);
    world.0.borrow_mut().floor.insert(kr.header().store_id, 3);
    let (_, pk) = derive_sender_keypair(&mut rng).unwrap();
    for (kind, params) in hardware_factor_cases(pk) {
        let parsed = replace_single_factor(&kr, kind, params);
        world.0.borrow_mut().volatile_keyring = Some(parsed.to_bytes());
        let err = world
            .with_env(true, |e| {
                Store::open(
                    e,
                    &parsed,
                    slot_id,
                    &Inputs::default(),
                    MissingFloor::Refuse,
                )
            })
            .unwrap_err();
        assert_eq!(err, OpenError::FactorKey(KeyError::Unavailable));
    }
}

fn copy_output(src: &FactorOutput) -> FactorOutput {
    let mut copy = FactorOutput::zeroed();
    copy.as_mut_bytes().copy_from_slice(src.bytes());
    copy
}

#[test]
fn flipping_any_single_bit_in_a_valid_keyring_never_opens() {
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"bitflip-test-1").unwrap();
    let (kr, slot_id, _) = build_desktop_keyring(&mut rng, &pwd, 1);
    let salt = kr.slots()[0].entries[0].salt;
    let output = derive_password_output(&pwd, salt, PasswordParams::PINNED).unwrap();
    assert!(open_with_outputs(&kr, slot_id, &[copy_output(&output)], None).is_ok());
    let bytes = kr.to_bytes();
    for byte_idx in 0..bytes.len() {
        for bit in 0..8u8 {
            let mut mutated = bytes.clone();
            mutated[byte_idx] ^= 1u8 << bit;
            let Ok(parsed) = Keyring::parse(&mutated, Platform::Desktop) else {
                continue;
            };
            let id = parsed.slots()[0].id;
            let err = open_with_outputs(&parsed, id, &[copy_output(&output)], None).unwrap_err();
            assert_ne!(err, OpenError::SlotNotFound);
        }
    }
}

#[test]
fn unlock_derives_slot_keypair_before_fetching_phone_binding() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"unlock-order-pw").unwrap();
    let (kr, slot_id, _) = build_phone_keyring(&world, &mut rng, &pwd);
    world.void_alias(&crate::platform::binding_alias(kr.header().binding_id));

    crate::wipe::test_hooks::clear();
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let err = world
        .with_env(false, |env| {
            Store::open(env, &kr, slot_id, &inputs, MissingFloor::Refuse)
        })
        .unwrap_err();
    let events = crate::wipe::test_hooks::take();
    assert_eq!(err, OpenError::BindingKey(KeyError::Voided));
    assert!(events.iter().any(|e| e.kind == "Hkdf" && e.all_zero));
    assert!(events.iter().any(|e| e.kind == "DerivedPk" && e.all_zero));
}

#[test]
fn missing_password_refuses_before_any_keystore_prompt() {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pwd = Password::from_bytes(b"needs-pwd-first").unwrap();
    let (kr, slot_id, _) = build_phone_keyring(&world, &mut rng, &pwd);
    world.clear_calls();

    let err = world
        .with_env(false, |env| {
            Store::open(env, &kr, slot_id, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();

    assert_eq!(err, OpenError::MissingPassword);
    assert!(world.calls().is_empty());
}

#[test]
fn open_drops_factor_outputs_after_seed_and_binding_before_slot_set() {
    let (world, mut rng) = (FakeWorld::new(), ScriptedEntropy::new());
    let pwd = Password::from_bytes(b"drop-order-pw-1").unwrap();
    let (kr, slot_id, _) = build_phone_keyring(&world, &mut rng, &pwd);
    crate::wipe::test_hooks::clear();
    let inputs = Inputs {
        password: Some(&pwd),
    };
    world
        .with_env(false, |e| {
            let unpinned = BindingKey::unpinned(kr.header().binding_id);
            Store::open_without_floor(e, &kr, slot_id, &inputs, unpinned)
        })
        .expect("phone open");
    let kinds: Vec<&str> = crate::wipe::test_hooks::take()
        .into_iter()
        .map(|e| e.kind)
        .collect();
    let pos = |want| kinds.iter().position(|k| *k == want).unwrap();
    let rpos = |want| kinds.iter().rposition(|k| *k == want).unwrap();
    assert!(rpos("FactorOutput") < pos("DerivedPk"), "events: {kinds:?}");
    assert!(pos("BindingAnswer") < rpos("Hkdf"), "events: {kinds:?}");
    let key_before_pk = pos("SlotSetKey") < pos("SlotSetRecipientPk");
    assert!(key_before_pk, "events: {kinds:?}");
}

mod keychain;
