//! A missing adapter or an unsupported root stops an operation before any key, credential, prompt
//! or password derivation.

use super::fake::{Devices, SECURITY, TOUCH};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::wipe::test_hooks;
use crate::*;

const UNAVAILABLE: KeyError = KeyError::Unavailable;
const MISSING: ChangeError = ChangeError::NotCommitted(ChangeCause::Keystore(UNAVAILABLE));

struct Bench {
    dev: Devices,
    world: FakeWorld,
    rng: ScriptedEntropy,
}

impl Bench {
    fn new() -> Self {
        Self {
            dev: Devices::default(),
            world: FakeWorld::new(),
            rng: ScriptedEntropy::new(),
        }
    }

    fn reauthenticate(&mut self, store: &mut Store) -> Fresh {
        let id = store.slot_ids()[0];
        self.dev
            .run(&self.world, |e| {
                store.reauthenticate(e, id, &Inputs::default())
            })
            .unwrap()
    }

    fn create(
        &mut self,
        platform: Platform,
        factors: &[NewFactor<'_>],
    ) -> Result<Store, ChangeError> {
        let (rng, slot) = (&mut self.rng, NewSlot { factors });
        self.dev
            .run(&self.world, |e| Store::create(e, rng, platform, &slot))
    }

    fn open(&mut self, store: &Store, inputs: &Inputs<'_>) -> Result<(), OpenError> {
        let (kr, id) = (store.keyring(), store.slot_ids()[0]);
        let opened = self.dev.run(&self.world, |e| {
            Store::open(e, kr, id, inputs, MissingFloor::Refuse)
        });
        opened.map(|_| ())
    }

    /// Everything that a refused operation must leave alone.
    fn touched(&self) -> (usize, usize, usize, usize) {
        let fido = &self.dev.fido;
        let chip = &self.dev.chip;
        let prompts = fido.assertions.len() + chip.peers.len();
        (
            fido.created.len(),
            chip.create_calls,
            prompts,
            self.rng.log().len(),
        )
    }
}

fn password() -> Password {
    Password::from_bytes(b"correct horse").unwrap()
}

fn argon2_runs() -> usize {
    let events = test_hooks::take();
    events.iter().filter(|e| e.kind == "Argon2Blocks").count()
}

#[test]
fn create_with_a_missing_later_adapter_touches_nothing() {
    let word = password();
    let typed = NewFactor::Password {
        typed: &word,
        retyped: &word,
    };
    argon2_runs();
    let mut bench = Bench::new();
    let slot = [SECURITY, typed, NewFactor::Keychain];
    assert_eq!(bench.create(Platform::Desktop, &slot).unwrap_err(), MISSING);
    assert_eq!(bench.touched(), (0, 0, 0, 0));
    bench.dev.no_enclave = true;
    assert_eq!(
        bench
            .create(Platform::Desktop, &[SECURITY, TOUCH])
            .unwrap_err(),
        MISSING
    );
    assert_eq!(bench.touched(), (0, 0, 0, 0));
    assert_eq!(argon2_runs(), 0);
}

#[test]
fn add_and_replace_with_a_missing_later_adapter_touch_nothing() {
    let mut bench = Bench::new();
    let mut store = bench.create(Platform::Desktop, &[SECURITY]).unwrap();
    let id = store.slot_ids()[0];
    let slot = NewSlot {
        factors: &[SECURITY, NewFactor::Keychain],
    };
    for replace in [false, true] {
        let fresh = bench.reauthenticate(&mut store);
        let before = bench.touched();
        let (dev, rng) = (&mut bench.dev, &mut bench.rng);
        let result = dev.run(&bench.world, |e| match replace {
            false => store.add(e, rng, fresh, &slot),
            true => store.replace(e, rng, fresh, id, &slot),
        });
        assert_eq!(result.unwrap_err(), MISSING);
        assert_eq!(bench.touched(), before);
    }
}

#[test]
fn a_root_without_the_record_makes_no_credential() {
    let slot = [SECURITY, TOUCH];
    let mut clean = Bench::new();
    clean.create(Platform::Desktop, &slot).unwrap();
    let calls = clean.world.calls();
    let write = calls
        .iter()
        .position(|call| *call == "root.write_pending")
        .unwrap();
    let mut bench = Bench::new();
    bench.world.set_fail_once_at(Some(write));
    let err = bench.create(Platform::Desktop, &slot).unwrap_err();
    assert!(
        matches!(err, ChangeError::NotCommitted(ChangeCause::Io(_))),
        "{err:?}"
    );
    assert_eq!(
        (bench.dev.fido.created.len(), bench.dev.chip.create_calls),
        (0, 0)
    );
}

#[test]
fn open_with_a_missing_later_adapter_prompts_and_derives_nothing() {
    let word = password();
    let typed = NewFactor::Password {
        typed: &word,
        retyped: &word,
    };
    let mut bench = Bench::new();
    let store = bench
        .create(Platform::Desktop, &[typed, SECURITY, TOUCH])
        .unwrap();
    let before = bench.touched();
    argon2_runs();
    bench.dev.no_enclave = true;
    let inputs = Inputs {
        password: Some(&word),
    };
    let err = bench.open(&store, &inputs).unwrap_err();
    assert_eq!(err, OpenError::FactorKey(UNAVAILABLE));
    assert_eq!((bench.touched(), argon2_runs()), (before, 0));
}

#[cfg(feature = "mac-signer")]
#[test]
fn mac_operations_without_an_enclave_touch_nothing() {
    let mut bench = Bench::new();
    bench.dev.no_enclave = true;
    assert_eq!(
        bench.create(Platform::MacSigner, &[SECURITY]).unwrap_err(),
        MISSING
    );
    assert_eq!(bench.touched(), (0, 0, 0, 0));
    bench.dev.no_enclave = false;
    let store = bench.create(Platform::MacSigner, &[SECURITY]).unwrap();
    let before = bench.touched();
    bench.dev.no_enclave = true;
    let err = bench.open(&store, &Inputs::default()).unwrap_err();
    assert_eq!(err, OpenError::BindingKey(UNAVAILABLE));
    assert_eq!(bench.touched(), before);
}
