use super::*;
use crate::keychain::fake::Items;

#[test]
fn keychain_canary_crosses_the_platform_boundary_only_at_deposit() {
    let world = FakeWorld::new();
    let mut items = Items::default();
    let mut rng = ScriptedEntropy::new();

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
    let material = items.values[names.account()].as_bytes();
    assert_eq!(factor, &kr.slots()[0].entries[0]);
    record_names(&world, &items);
    assert_no_secret_leaked(&world, [material, store.master_key().bytes()]);
}

fn record_names(world: &FakeWorld, items: &Items) {
    let names = &items.deposited[0].0;
    for name in items.reads.iter().chain([names]) {
        let mut w = world.0.borrow_mut();
        w.outward.push(name.account().as_bytes().into());
        w.outward.push(name.application_tag().as_bytes().into());
    }
}
