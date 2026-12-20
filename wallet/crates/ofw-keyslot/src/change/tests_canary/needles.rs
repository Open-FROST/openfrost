use std::io::Write;

use ofw_secret::Secret;
use sha2::{digest::FixedOutputReset, Digest, Sha256};

use crate::fakes::FakeWorld;
use crate::wipe::Wiped;

fn expand_needles(secret: &[u8]) -> Vec<Secret> {
    let mut state = Wiped::new("canary SHA-256 state");
    let hash = state.put(Sha256::new());
    hash.update(secret);
    let mut digest = Secret::zeroed(crate::keys::KEY_LEN);
    FixedOutputReset::finalize_into_reset(hash, digest.as_mut_bytes().into());
    let mut needles = Vec::new();
    for raw in [secret, digest.as_bytes()] {
        let mut lower = Secret::with_capacity(raw.len() * 2);
        for byte in raw {
            write!(&mut lower, "{byte:02x}").unwrap();
        }
        let mut upper = Secret::from_bytes(lower.as_bytes());
        upper.as_mut_bytes().make_ascii_uppercase();
        needles.extend([Secret::from_bytes(raw), lower, upper]);
    }
    needles
}

pub(super) fn assert_no_secret_leaked<'a>(
    world: &FakeWorld,
    secrets: impl IntoIterator<Item = &'a [u8]>,
) {
    let w = world.0.borrow();
    assert!(!w.outward.is_empty());
    for secret in secrets {
        for needle in expand_needles(secret) {
            for record in &w.outward {
                let found = record.windows(needle.len()).any(|w| w == needle.as_bytes());
                assert!(!found, "a secret reached the platform layer");
            }
        }
    }
}

#[test]
fn canary_digest_and_hex_comparisons_use_wiping_storage() {
    let mut values: Vec<ofw_secret::Secret> = expand_needles(b"abc");
    assert!(values.iter().any(|s| s.as_bytes() == b"616263"));
    assert!(values.iter().any(
        |s| s.as_bytes() == b"BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
    ));
    let hooks: Vec<_> = values
        .iter_mut()
        .map(ofw_secret::Secret::record_on_drop)
        .collect();
    drop(values);
    for hook in hooks {
        let after = hook.lock().unwrap().take().unwrap();
        assert_eq!(after.len, 0);
        assert!(after.bytes.iter().all(|b| *b == 0));
    }
}

#[test]
fn canary_digest_and_hmac_states_wipe_after_finalizing() {
    use crate::wipe::test_hooks;
    let world = FakeWorld::new();
    let alias = "test binding";
    world.insert_alias(alias, crate::KeyRole::Binding);
    test_hooks::clear();
    let mut answer = super::fake_answer(&world, alias, b"test");
    let hook = answer.record_on_drop();
    drop(expand_needles(answer.as_bytes()));
    drop(answer);
    let events = test_hooks::take();
    for label in ["test HMAC state", "canary SHA-256 state"] {
        let event = events
            .iter()
            .find(|event| event.kind == label)
            .expect(label);
        assert!(event.len > 0 && event.all_zero);
    }
    let after = hook.lock().unwrap().take().unwrap();
    assert!(after.bytes.iter().all(|b| *b == 0));
}
