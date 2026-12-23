//! Combined CTAP and Enclave fixtures. Only public test values appear in these cases.

use super::{parse_cases, Case};
use crate::derive::{slot_seed, slot_transcript};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::hardware::fake::{Devices, SECURITY, TOUCH};
use crate::keys::{ID_LEN, POINT_LEN, SALT_LEN};
use crate::*;

const CASES: &str = include_str!("../../tests/vectors/hardware.txt");
const FIRST: usize = HEADER_LEN + ID_LEN + 1;
const PARAM_LEN: usize = 1 + SALT_LEN;
const PARAMS: usize = PARAM_LEN + 2;
const CREDENTIAL_LEN: usize = 2 + ID_LEN + POINT_LEN;
const CREDENTIAL: usize = CREDENTIAL_LEN + 2;
const FIXTURE_ID_LEN: usize = 64;
const TOUCH_ENTRY: usize = FIRST + PARAMS + CREDENTIAL + FIXTURE_ID_LEN;

fn desktop() -> Case {
    parse_cases(CASES).remove(0)
}

fn draws(c: &Case) -> ScriptedEntropy {
    let mut rng = ScriptedEntropy::new();
    for (draw, key) in [
        (Draw::StoreId, "store"),
        (Draw::SenderKey, "sender"),
        (Draw::MasterKey, "master"),
        (Draw::SlotId, "slot"),
        (Draw::FactorSalt, "touch_salt"),
        (Draw::FactorSalt, "salt"),
        (Draw::WrapEphemeral, "ikm_e"),
        (Draw::SlotSetR, "r"),
    ] {
        rng.queue(draw, c.hex(key));
    }
    if let Some(binding) = c.opt_raw("binding_id") {
        rng.queue(Draw::BindingId, ofw_codec::hex::decode(binding).unwrap());
    }
    rng
}

fn enroll(c: &Case, platform: Platform, dev: &mut Devices, world: &FakeWorld) -> Store {
    dev.fido.fixture = Some(ofw_secret::Secret::from_bytes(&c.hex("security")));
    let mut rng = draws(c);
    let spec = NewSlot {
        factors: &[TOUCH, SECURITY],
    };
    let store = dev
        .run(world, |env| Store::create(env, &mut rng, platform, &spec))
        .unwrap();
    assert_eq!(store.keyring().to_bytes(), c.hex("keyring"));
    assert!(store.master_key().bytes() == c.hex("master"));
    store
}

fn device_outputs(kr: &Keyring, dev: &mut Devices, world: &FakeWorld) -> Vec<FactorOutput> {
    let slot = &kr.slots()[0];
    let output = |env: &mut Env<'_>, entry: &FactorEntry| {
        FactorId::new(kr.header(), slot.id, entry.salt).output(env.keystore, entry, 0)
    };
    dev.run(world, |env| {
        let outputs = slot.entries.iter().map(|entry| output(env, entry));
        outputs.collect::<Result<_, _>>().unwrap()
    })
}

fn verify_outputs(c: &Case, store: &Store, dev: &mut Devices, world: &FakeWorld) {
    let kr = store.keyring();
    let slot = &kr.slots()[0];
    let outputs = device_outputs(kr, dev, world);
    assert!(outputs[0].bytes() == c.hex("security"));
    assert!(outputs[1].bytes() == c.hex("touch"));
    assert_eq!(dev.chip.peers.last().unwrap(), &c.arr("peer"));
    let t = slot_transcript(&kr.header().static_bytes(), &slot.description());
    assert_eq!(t, c.arr("transcript"));
    assert!(slot_seed(&t, &outputs).bytes() == c.hex("seed"));
    let (opened, _) = dev
        .run(world, |env| {
            Store::open(env, kr, slot.id, &Inputs::default(), MissingFloor::Refuse)
        })
        .unwrap();
    assert!(bool::from(opened.master_key().ct_eq(store.master_key())));
}

#[test]
fn desktop_hardware_bytes_and_outputs() {
    let (mut dev, world, c) = (Devices::default(), FakeWorld::new(), desktop());
    let store = enroll(&c, Platform::Desktop, &mut dev, &world);
    verify_outputs(&c, &store, &mut dev, &world);
    assert!(dev.chip.keys.keys().eq([c.raw("touch_tag")]));
}

fn rejects(raw: &[u8], err: FormatError) {
    assert_eq!(Keyring::parse(raw, Platform::Desktop).unwrap_err(), err);
}

#[test]
fn bounds_before_copying() {
    let ring = desktop().hex("keyring");
    for (offset, value, error) in [
        (FIRST + PARAM_LEN, 1, FormatError::BadParamsLength),
        (TOUCH_ENTRY + PARAM_LEN, 64, FormatError::BadParamsLength),
        (
            FIRST + PARAMS + CREDENTIAL_LEN,
            0,
            FormatError::BadFidoCredentialIdLength,
        ),
        (
            FIRST + PARAMS + CREDENTIAL_LEN,
            1024,
            FormatError::BadFidoCredentialIdLength,
        ),
        (
            FIRST + PARAMS + CREDENTIAL_LEN,
            63,
            FormatError::BadParamsLength,
        ),
    ] {
        let mut bad = ring.clone();
        bad[offset..offset + 2].copy_from_slice(&u16::to_le_bytes(value));
        rejects(&bad, error);
    }
    for end in [TOUCH_ENTRY - 1, TOUCH_ENTRY + PARAMS + POINT_LEN - 1] {
        rejects(&ring[..end], FormatError::TruncatedFactor);
    }
}

#[test]
fn refuses_off_curve_points_and_touch_on_phone() {
    let mut ring = desktop().hex("keyring");
    for (offset, error) in [
        (
            FIRST + PARAMS + CREDENTIAL_LEN - POINT_LEN,
            FormatError::InvalidFidoCredentialKey,
        ),
        (TOUCH_ENTRY + PARAMS, FormatError::InvalidTouchIdKey),
    ] {
        let mut bad = ring.clone();
        bad[offset + 1..offset + POINT_LEN].fill(0);
        rejects(&bad, error);
    }
    ring[KEYRING_MAGIC.len() + 1] = Platform::Phone.code();
    assert_eq!(
        Keyring::parse(&ring, Platform::Phone).unwrap_err(),
        FormatError::DisallowedFactorForPlatform
    );
}

#[cfg(not(feature = "mac-signer"))]
#[test]
fn mac_signer_is_disabled_by_default() {
    let mut ring = desktop().hex("keyring");
    ring[KEYRING_MAGIC.len() + 1] = 3;
    rejects(&ring, FormatError::UnknownPlatform);
}

#[cfg(feature = "mac-signer")]
mod mac;
