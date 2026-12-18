//! Minimal key-event and widget-id helpers shared across chrome integration tests.

use ofw_ui::{A11yKey, Event, Key, Mods, NodeId, NodeIdMap};

pub fn key(k: Key, mods: Mods) -> Event {
    Event::Key {
        key: k,
        mods,
        down: true,
    }
}

pub fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}
