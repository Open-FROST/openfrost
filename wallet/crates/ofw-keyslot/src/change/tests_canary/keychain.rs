use super::*;
use crate::keychain::fake::Items;
use crate::keys::KEY_LEN;

#[test]
fn keychain_canary_crosses_the_platform_boundary_only_at_deposit() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();
    let material = [0xcd; KEY_LEN];
    rng.queue(Draw::KeychainSecret, material.to_vec());
    let spec = NewSlot {
        factors: &[NewFactor::Keychain],
    };
    let store = items
        .run(&world, |e| {
            Store::create(e, &mut rng, Platform::Desktop, &spec)
        })
        .unwrap();
    let slot = store.slot_ids()[0];
    let kr = store.keyring();
    let inputs = Inputs::default();
    items
        .run(&world, |e| {
            Store::open(e, kr, slot, &inputs, MissingFloor::Refuse)
        })
        .unwrap();
    assert_eq!(items.deposited.len(), 1);
    let (names, factor) = &items.deposited[0];
    assert!(items.values[names.account()].as_bytes() == material);
    assert_eq!(factor, &kr.slots()[0].entries[0]);
    record_names(&world, &items);
    let secrets = [material.to_vec(), store.master_key().bytes().to_vec()];
    assert_no_secret_leaked(&world, &secrets);
}

fn record_names(world: &FakeWorld, items: &Items) {
    let names = &items.deposited[0].0;
    for name in items.reads.iter().chain([names]) {
        let mut w = world.0.borrow_mut();
        w.outward.push(name.account().as_bytes().into());
        w.outward.push(name.application_tag().as_bytes().into());
    }
}
