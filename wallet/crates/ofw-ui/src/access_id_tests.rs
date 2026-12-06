//! Unit tests for the bookkeeping inside [`NodeIdMap`].

use super::*;

#[test]
fn releasing_two_generations_of_one_key_keeps_one_record() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::model("tx", 1);
    for _ in 0..100 {
        let first = map.id_for_key(key.clone());
        map.retire(first);
        let second = map.id_for_key(key.clone());
        map.retire(second);
        map.release(first);
        map.release(second);
        assert_eq!(map.id_for_key(key.clone()), second);
    }
    assert_eq!(map.released.counts(), (0, 0, 0));
}

#[test]
fn a_key_rebuilt_before_each_release_keeps_no_old_records() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::model("row", 7);
    let mut current = map.id_for_key(key.clone());
    for _ in 0..100 {
        map.retire(current);
        let next = map.id_for_key(key.clone());
        map.release(current);
        current = next;
    }
    assert_eq!(map.released.counts(), (0, 0, 0));
}

#[test]
fn a_widget_rebuilt_with_its_alias_owns_that_alias() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::widget("send");
    let first = map.id_for_key(key.clone());
    map.retire(first);
    let alias = map.resolve_for_build(first);
    assert_eq!(map.id_for_key(key), alias);
    // A rebuild hands the alias to a new widget as its own id, so actions on the alias must
    // reach that widget rather than the cached widget it replaced.
    assert_eq!(map.resolve_for_build(alias), alias);
    assert_eq!(map.raw_widget_id(alias), alias);
}

#[test]
fn a_cached_widget_returning_after_its_alias_died_keeps_its_key() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::widget("send");
    let first = map.id_for_key(key.clone());
    map.retire(first);
    let alias = map.resolve_for_build(first);
    map.release(first);
    map.retire(alias);
    assert_eq!(map.resolve_for_build(first), first);
    assert_eq!(map.id_for_key(key), first);
}

#[test]
fn a_cached_widget_keeps_its_key_after_its_alias_is_released_too() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::widget("send");
    let first = map.id_for_key(key.clone());
    map.retire(first);
    let alias = map.resolve_for_build(first);
    map.release(first);
    map.retire(alias);
    map.release(alias);
    assert_eq!(map.resolve_for_build(first), first);
    assert_eq!(map.id_for_key(key), first);
}

#[test]
fn a_million_released_keys_stay_capped_and_forgotten_keys_get_fresh_ids() {
    let mut map = NodeIdMap::new();
    let (mut first_id, mut last_id) = (None, None);
    for row in 0..1_000_000_u64 {
        let id = map.id_for_key(A11yKey::model("row", row));
        first_id.get_or_insert(id);
        last_id = Some(id);
        map.retire(id);
        map.release(id);
    }
    let cap = released::MAX_RELEASED_RECORDS;
    assert_eq!(map.released.counts(), (cap, cap, cap));

    let returning_old = map.id_for_key(A11yKey::model("row", 0));
    assert_ne!(Some(returning_old), first_id);
    assert!(returning_old > last_id.unwrap());
    assert_eq!(
        map.id_for_key(A11yKey::model("row", 999_999)),
        last_id.unwrap()
    );
}
