use std::io::Write;

use ofw_secret::Secret;
use sha2::{Digest, Sha256};

use crate::fakes::FakeWorld;
use crate::wipe::Wiped;

fn expand_needles(secret: &[u8]) -> Vec<Secret> {
    let mut hash = Wiped::new("canary digest");
    let digest = hash.put(Sha256::digest(secret));
    let mut needles = Vec::new();
    for raw in [secret, digest.as_slice()] {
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
