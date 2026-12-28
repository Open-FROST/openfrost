//! The Touch ID and binding peer points come from RFC 9380, and never from the keyring's writer.

use super::enclave::peer;
use super::fake::Devices;
use crate::fakes::FakeWorld;
use crate::open::open_with_outputs;
use crate::vectors::{parse_cases, split_outputs};
use crate::*;
use ofw_secret::Secret;
use p256::SecretKey;

const HASH_TO_CURVE: &str = include_str!("../../tests/vectors/hash_to_curve.txt");
const HARDWARE: &str = include_str!("../../tests/vectors/hardware.txt");

#[test]
fn rfc_9380_vectors_pass_through_the_production_helper() {
    let cases = parse_cases(HASH_TO_CURVE);
    assert_eq!(cases.len(), 5);
    for case in &cases {
        let (msg, dst, point) = (case.hex("msg"), case.hex("dst"), case.arr("point"));
        assert_eq!(peer(&[&msg], &dst).unwrap(), point, "{}", case.name);
        let (head, tail) = msg.split_at(msg.len() / 2);
        assert_eq!(peer(&[head, tail], &dst).unwrap(), point, "{}", case.name);
    }
}

/// A writer who knows the Touch ID public key can pick a peer `aG` and compute the answer without
/// the Enclave. The wallet hashes its own peer point, so the real key never gives that answer.
#[test]
fn a_store_sealed_for_a_chosen_peer_never_opens() {
    let mut cases = parse_cases(HARDWARE);
    let case = cases.pop().unwrap();
    assert_eq!(case.name, "chosen-peer");
    let kr = Keyring::parse(&case.hex("keyring"), Platform::Desktop).unwrap();
    let slot = kr.slots()[0].id;
    let mut outputs = split_outputs(&case.hex("security"), &case.name);
    outputs.extend(split_outputs(&case.hex("touch"), &case.name));
    // The writer's own answers open it, so only the peer point can stop the real devices.
    open_with_outputs(&kr, slot, &outputs, None).unwrap();

    let (mut dev, world) = (Devices::default(), FakeWorld::new());
    world.0.borrow_mut().volatile_keyring = Some(kr.to_bytes());
    dev.fido.fixture = Some(Secret::from_bytes(&case.hex("security")));
    let tag = FactorId::new(kr.header(), slot, Salt::new(case.arr("touch_salt"))).touch_id_tag();
    let key = SecretKey::from_slice(&[1; 32]).unwrap();
    dev.chip.keys.insert(tag, key);
    let inputs = Inputs::default();
    let opened = dev.run(&world, |e| {
        Store::open(e, &kr, slot, &inputs, MissingFloor::Accept)
    });
    assert_eq!(opened.unwrap_err(), OpenError::WrapFailed);
    assert_eq!(dev.chip.peers.len(), 1);
    assert_ne!(dev.chip.peers[0], case.arr("peer"));
}
