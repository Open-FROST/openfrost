//! Unit tests for ids that no key names.

use super::*;

#[test]
fn a_keyless_id_retired_twice_keeps_one_live_id() {
    let mut map = NodeIdMap::new();
    let first = NodeId::next();
    assert_eq!(map.resolve_for_build(first), first);
    map.retire(first);
    let second = map.resolve_for_build(first);
    assert_ne!(second, first, "a retired id came back before its release");
    map.retire(second);
    let third = map.resolve_for_build(first);
    assert_eq!(map.resolve_for_build(second), third);
    assert_eq!(
        [first, second].map(|id| map.resolve_live(id)),
        [third, third]
    );
    map.release(first);
    map.release(second);
    assert_eq!(
        [first, second].map(|id| map.resolve_live(id)),
        [third, third]
    );
}

#[test]
fn a_keyless_id_released_before_its_return_takes_itself_back() {
    let mut map = NodeIdMap::new();
    let first = NodeId::next();
    let _ = map.resolve_for_build(first);
    map.retire(first);
    map.release(first);
    assert_eq!(map.resolve_for_build(first), first);
    assert_eq!(map.resolve_live(first), first);
}

#[test]
fn a_widget_holding_a_keyless_alias_meets_the_first_id_in_either_order() {
    for alias_first in [true, false] {
        let mut map = NodeIdMap::new();
        let first = NodeId::next();
        let _ = map.resolve_for_build(first);
        map.retire(first);
        let alias = map.resolve_for_build(first);
        map.retire(alias);
        let (a, b) = match alias_first {
            true => (map.resolve_for_build(alias), map.resolve_for_build(first)),
            false => (map.resolve_for_build(first), map.resolve_for_build(alias)),
        };
        assert_eq!(a, b, "the two ids of one node parted");
    }
}
