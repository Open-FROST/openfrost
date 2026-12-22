//! The caller supplies the file lock, a state backend and two views of its entropy path.

use super::{FakeKey, InfoSpec, KeyslotClient, Prompts, ScriptedEntropy, PIN};
use ofw_keyslot::*;
use std::{fs, path::PathBuf};

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct State;

impl States for State {
    fn write(&mut self, _: u64, _: &StateKey) -> Result<(), StateError> {
        Ok(())
    }
    fn check(&mut self, _: u64, _: &StateKey) -> Result<(), StateError> {
        Ok(())
    }
    fn adopt(&mut self, _: u64, _: &StateKey) -> Result<(), StateError> {
        Ok(())
    }
}

struct Draws(u8);

impl Entropy for Draws {
    fn fill(&mut self, _: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        self.0 += 1;
        out.fill(self.0);
        Ok(())
    }
}

fn round_trip(root: &mut DirRoot, client: &mut KeyslotClient<'_>) {
    let mut keys = HardwareKeystore {
        base: &mut NoKeystore,
        security_key: Some(client),
        enclave: None,
    };
    let mut env = Env {
        root,
        keystore: &mut keys,
        states: &mut State,
        floor: None,
    };
    let slot = NewSlot {
        factors: &[NewFactor::SecurityKey { require_uv: true }],
    };
    let store = Store::create(&mut env, &mut Draws(0), Platform::Desktop, &slot).unwrap();
    let id = store.slot_ids()[0];
    drop(store);
    let Start::Keyring(kr) = start(&mut env, Platform::Desktop).unwrap() else {
        panic!("missing store")
    };
    Store::open(&mut env, &kr, id, &Inputs::default(), MissingFloor::Refuse).unwrap();
}

#[test]
fn create_then_open_through_the_client() {
    let directory = std::env::temp_dir().join(format!("ofw-fido-store-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let dir = Temp(directory);
    let mut root = DirRoot::open(dir.0.clone()).unwrap();
    let mut key = FakeKey::new(InfoSpec::pin_key(), Some(PIN));
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    round_trip(&mut root, &mut client);
    assert_eq!(key.seen.salts.len(), 3);
    assert!(key.seen.salts.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(prompts.pins, 4);
}
