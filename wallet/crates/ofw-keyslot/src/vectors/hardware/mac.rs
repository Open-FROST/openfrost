use super::*;
use crate::derive::psk_id;
use crate::open::open_with_outputs;

const MAC: Platform = Platform::MacSigner;
const BINDING: usize = STATIC_HEADER_LEN + 2 * size_of::<u64>();

fn case() -> Case {
    parse_cases(CASES).remove(1)
}

#[test]
fn mac_signer_profile() {
    assert_eq!(MAC.code(), 3);
    for kind in [
        FactorKind::Password,
        FactorKind::TouchId,
        FactorKind::SecurityKey,
    ] {
        assert!(kind.allowed_on(MAC));
    }
    for kind in [
        FactorKind::PhonePin,
        FactorKind::Fingerprint,
        FactorKind::Keychain,
    ] {
        assert!(!kind.allowed_on(MAC));
        let mut ring = case().hex("keyring");
        ring[FIRST] = kind.code();
        assert_eq!(
            Keyring::parse(&ring, MAC).unwrap_err(),
            FormatError::DisallowedFactorForPlatform
        );
    }
}

#[test]
fn mac_signer_header_checks() {
    let mut ring = case().hex("keyring");
    ring[FIRST - 1] = 7;
    assert_eq!(
        Keyring::parse(&ring, MAC).unwrap_err(),
        FormatError::BadFactorCount
    );
    let mut ring = case().hex("keyring");
    assert_eq!(
        Keyring::parse(&ring, Platform::Desktop).unwrap_err(),
        FormatError::WrongPlatform
    );
    ring[BINDING..BINDING + ID_LEN].fill(0);
    assert_eq!(
        Keyring::parse(&ring, MAC).unwrap_err(),
        FormatError::ZeroMacBindingId
    );
}

#[test]
fn mac_signer_keyring_and_binding() {
    let (mut dev, world, c) = (Devices::default(), FakeWorld::new(), case());
    let store = enroll(&c, MAC, &mut dev, &world);
    let kr = store.keyring();
    let slot = &kr.slots()[0];
    assert_eq!(dev.chip.peers[1], c.arr("bind_peer"));
    assert_eq!(psk_id(store.binding_id(), slot.id), c.arr("psk_id"));
    let mut outputs = super::super::split_outputs(&c.hex("security"), &c.name);
    outputs.extend(super::super::split_outputs(&c.hex("touch"), &c.name));
    let mut binding = super::super::secret_binding(c.arr("binding"));
    open_with_outputs(kr, slot.id, &outputs, Some(&binding)).unwrap();
    binding.as_mut_bytes()[0] ^= 1;
    assert_eq!(
        open_with_outputs(kr, slot.id, &outputs, Some(&binding)).unwrap_err(),
        OpenError::WrapFailed
    );
    assert!(open_with_outputs(kr, slot.id, &outputs, None).is_err());
    verify_outputs(&c, &store, &mut dev, &world);
    assert!(dev
        .chip
        .keys
        .keys()
        .eq([c.raw("bind_tag"), c.raw("touch_tag")]));
}

#[test]
fn mac_signer_monthly_rekey_retires_only_the_old_binding() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let spec = NewSlot {
        factors: &[SECURITY, TOUCH],
    };
    let mut store = dev
        .run(&world, |e| Store::create(e, &mut rng, MAC, &spec))
        .unwrap();
    let slot = store.slot_ids()[0];
    let old = store.binding_id();
    let saved = store.keyring().to_bytes();
    dev.run(&world, |e| store.rekey(e, &mut rng, Rekey::Monthly))
        .unwrap();
    assert_ne!(old, store.binding_id());
    let kr = store.keyring();
    let salt = kr.slots()[0].entries[1].salt;
    let touch = FactorId::new(kr.header(), slot, salt).touch_id_tag();
    let bind = format!("org.openfrost.signer.bind.{}", store.binding_id().to_hex());
    assert!(dev.chip.keys.keys().eq([&bind, &touch]));
    assert_eq!(dev.fido.assertions.len(), 2);
    dev.run(&world, |e| {
        store.reauthenticate(e, slot, &Inputs::default())
    })
    .unwrap();
    rejects_before_floor(&world, &mut dev, slot, saved);
}

fn rejects_before_floor(world: &FakeWorld, dev: &mut Devices, slot: SlotId, saved: Vec<u8>) {
    let stale = Keyring::parse(&saved, MAC).unwrap();
    world.0.borrow_mut().volatile_keyring = Some(saved);
    let err = dev
        .run(world, |e| {
            Store::open(e, &stale, slot, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap_err();
    assert_eq!(err, OpenError::BelowFloor);
}

#[test]
fn mac_signer_cannot_create_with_a_zero_binding_or_an_unavailable_enclave() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    let slot = NewSlot {
        factors: &[SECURITY],
    };
    rng.queue(Draw::BindingId, vec![0; ID_LEN]);
    let err = dev
        .run(&world, |e| Store::create(e, &mut rng, MAC, &slot))
        .unwrap_err();
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::Entropy(EntropyError))
    );
    assert!(dev.chip.keys.is_empty());
    let err = world
        .with_env(true, |e| Store::create(e, &mut rng, MAC, &slot))
        .unwrap_err();
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::Keystore(KeyError::Unavailable))
    );
}

#[test]
fn mac_signer_creation_rolls_back_both_keys() {
    let (mut dev, world, mut rng) = (Devices::default(), FakeWorld::new(), ScriptedEntropy::new());
    dev.fido.unstable = true;
    let slot = NewSlot {
        factors: &[TOUCH, SECURITY],
    };
    let err = dev
        .run(&world, |e| Store::create(e, &mut rng, MAC, &slot))
        .unwrap_err();
    assert_eq!(
        err,
        ChangeError::NotCommitted(ChangeCause::EnrollmentFailed)
    );
    assert!(dev.chip.keys.is_empty());
    assert_eq!(dev.chip.peers.len(), 5);
}

#[test]
fn mac_signer_uses_the_signer_relying_party() {
    assert!(MAC.is_signer());
    assert!(Platform::Phone.is_signer());
    assert!(!Platform::Desktop.is_signer());
}
