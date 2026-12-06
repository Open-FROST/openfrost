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
fn a_key_rebuilt_before_each_release_keeps_one_holder_record() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::model("row", 7);
    let mut current = map.id_for_key(key.clone());
    for _ in 0..100 {
        map.retire(current);
        let next = map.id_for_key(key.clone());
        // The key moves onto the retired id's alias, so a widget that holds the old id follows.
        assert_eq!(map.resolve_live(current), next);
        map.release(current);
        current = next;
    }
    assert_eq!(map.released.counts(), (0, 1, 1));
}

#[test]
fn a_retired_key_and_its_cached_widget_meet_on_one_alias_in_either_order() {
    let key = A11yKey::widget("send");
    for key_first in [true, false] {
        let mut map = NodeIdMap::new();
        let raw = map.id_for_key(key.clone());
        map.retire(raw);
        let (alias, built) = if key_first {
            let alias = map.id_for_key(key.clone());
            (alias, map.resolve_for_build(raw))
        } else {
            let built = map.resolve_for_build(raw);
            (map.id_for_key(key.clone()), built)
        };
        assert_ne!(alias, raw);
        assert_eq!((built, map.resolve_live(raw)), (alias, alias));
    }
}

#[test]
fn an_id_a_build_passes_through_is_never_handed_out_again() {
    let mut map = NodeIdMap::new();
    let foreign = map.clone().id_for_key(A11yKey::widget("other"));
    assert_eq!(map.resolve_for_build(foreign), foreign);
    assert_ne!(map.id_for_key(A11yKey::widget("mine")), foreign);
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

fn release_once(map: &mut NodeIdMap, key: A11yKey) -> NodeId {
    let id = map.id_for_key(key);
    map.retire(id);
    map.release(id);
    id
}

#[test]
fn a_retained_widget_gets_its_key_back_after_4096_model_releases() {
    for key in [
        A11yKey::widget("send"),
        A11yKey::widget("dialog").part("ok"),
    ] {
        let mut map = NodeIdMap::new();
        let held = release_once(&mut map, key.clone());
        for row in 0..released::MAX_RELEASED_RECORDS as u64 {
            let _ = release_once(&mut map, A11yKey::model("row", row));
        }
        assert_eq!(map.resolve_for_build(held), held);
        assert_eq!(map.id_for_key(key), held);
    }
}

#[test]
fn ten_thousand_model_releases_keep_4096_model_records_beside_widget_records() {
    let mut map = NodeIdMap::new();
    let widget = A11yKey::widget("send");
    let held = release_once(&mut map, widget.clone());
    for row in 0..10_000_u64 {
        let record = A11yKey::model("row", row);
        let key = if row % 2 == 0 {
            record
        } else {
            record.part("cell-0")
        };
        let _ = release_once(&mut map, key);
    }
    let cap = released::MAX_RELEASED_RECORDS;
    assert_eq!(map.released.counts(), (cap + 1, cap + 1, cap));
    assert_eq!(map.id_for_key(widget), held);
}

#[test]
fn alias_generations_of_one_widget_key_keep_one_holder_record() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::widget("send");
    let mut raw = map.id_for_key(key.clone());
    for _ in 0..100 {
        map.retire(raw);
        let alias = map.resolve_for_build(raw);
        map.release(raw);
        assert_eq!(map.id_for_key(key.clone()), alias);
        // A widget rebuilt through the key owns the alias, which starts the next generation.
        raw = map.resolve_for_build(alias);
    }
    assert_eq!(map.released.counts(), (0, 1, 0));
}

#[test]
fn a_widget_key_rebuilt_under_a_new_id_drops_its_holder_record() {
    let mut map = NodeIdMap::new();
    let key = A11yKey::widget("send");
    let id1 = map.id_for_key(key.clone());
    map.retire(id1);
    let alias = map.resolve_for_build(id1);
    map.release(id1);
    map.retire(alias);
    let id3 = map.id_for_key(key.clone());
    map.release(alias);
    map.retire(id3);
    map.release(id3);

    // The cached widget holding id1 returns without the key, which now belongs to id3.
    assert_eq!(map.resolve_for_build(id1), id1);
    assert_eq!(map.lookup(&key), None);
    assert_eq!(map.id_for_key(key), id3);
    assert_eq!(map.released.counts(), (0, 0, 0));
}
