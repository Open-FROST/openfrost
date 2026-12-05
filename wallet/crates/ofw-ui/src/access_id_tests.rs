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
    assert!(map.released.is_empty());
    assert!(map.released_reverse.is_empty());
}
