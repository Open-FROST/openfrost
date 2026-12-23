//! Shared test fakes for entropy, keystore, durable root, states and desktop floor.

mod impls;
mod root;
mod world;

use hmac::{Hmac, Mac};
use ofw_secret::Secret;
use sha2::{digest::FixedOutputReset, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use crate::change::{NewFactor, NewSlot, Rekey};
use crate::entropy::{Draw, Entropy, EntropyError};
use crate::format::Platform;
use crate::store::Store;

#[allow(unused_imports)]
pub(crate) use impls::{FakeFloor, FakeKeystore, FakeStates};
#[allow(unused_imports)]
pub(crate) use root::FakeRoot;
#[allow(unused_imports)]
pub(crate) use world::{FakeWorld, StateDirRecord, WorldSwap};

pub(crate) fn hmac_answer(key: &[u8], message: &[u8]) -> Secret {
    let mut state = crate::wipe::Wiped::new("test HMAC state");
    let mac = state.put(<Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC key"));
    mac.update(message);
    let mut answer = Secret::zeroed(crate::keys::KEY_LEN);
    FixedOutputReset::finalize_into_reset(mac, answer.as_mut_bytes().into());
    answer
}

/// Creates a phone store and re-keys it nine times so its live `state_gen` equals 10 (`0x0a`).
pub(crate) fn phone_store_at_state_gen_ten() -> (FakeWorld, Store) {
    let world = FakeWorld::new();
    let mut rng = ScriptedEntropy::new();
    let pin = NewSlot {
        factors: &[NewFactor::PhonePin],
    };
    let mut store = world
        .with_env(false, |e| Store::create(e, &mut rng, Platform::Phone, &pin))
        .expect("create");
    for _ in 0..9 {
        world
            .with_env(false, |e| store.rekey(e, &mut rng, Rekey::Monthly))
            .expect("rekey");
    }
    assert_eq!(store.state_gen(), 10);
    (world, store)
}

/// Deterministic test entropy source with per-draw queues and fault injection.
#[derive(Clone, Default)]
pub(crate) struct ScriptedEntropy {
    queues: BTreeMap<&'static str, VecDeque<Rc<Secret>>>,
    log: Vec<(Draw, usize)>,
    drawn: Vec<(Draw, Rc<Secret>)>,
    counter: u64,
    fail_next: bool,
    fail_at_call: Option<usize>,
}

impl ScriptedEntropy {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn queue(&mut self, draw: Draw, mut bytes: Vec<u8>) {
        let value = Rc::new(Secret::from_bytes(&bytes));
        ofw_secret::wipe(&mut bytes);
        self.queues
            .entry(draw.label())
            .or_default()
            .push_back(value);
    }

    pub(crate) fn fail_next(&mut self) {
        self.fail_next = true;
    }

    pub(crate) fn fail_at(&mut self, call_index: usize) {
        self.fail_at_call = Some(call_index);
    }

    pub(crate) fn log(&self) -> &[(Draw, usize)] {
        &self.log
    }

    pub(crate) fn drawn(&self) -> &[(Draw, Rc<Secret>)] {
        &self.drawn
    }

    pub(crate) fn clear_log(&mut self) {
        self.log.clear();
    }
}

impl Entropy for ScriptedEntropy {
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        let index = self.log.len();
        self.log.push((draw, out.len()));
        if self.fail_next {
            self.fail_next = false;
            return Err(EntropyError);
        }
        if self.fail_at_call == Some(index) {
            return Err(EntropyError);
        }
        if let Some(bytes) = self
            .queues
            .get_mut(draw.label())
            .and_then(VecDeque::pop_front)
        {
            assert_eq!(bytes.len(), out.len(), "queued draw length mismatch");
            out.copy_from_slice(bytes.as_bytes());
            self.drawn.push((draw, bytes));
            return Ok(());
        }
        self.counter = self.counter.wrapping_add(1);
        let seed = self.counter.to_le_bytes();
        for (i, slot) in out.iter_mut().enumerate() {
            let tag = draw.label().as_bytes()[i % draw.label().len()];
            *slot = seed[i % seed.len()] ^ tag ^ (i as u8).wrapping_add(1);
        }
        self.drawn.push((draw, Rc::new(Secret::from_bytes(out))));
        Ok(())
    }
}
