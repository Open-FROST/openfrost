//! These tests hold the contract a platform bridge relies on: each pending event names a node in
//! the published snapshot, except `Destroyed`, and each published snapshot validates.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{ModalOverlay, Pinger, TestButton};
use ofw_ui::{
    A11yEvent, A11yKey, A11ySnapshot, App, Event, Key, Mods, NodeId, NodeIdMap, Size, Theme,
};

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn event_node(ev: &A11yEvent) -> Option<NodeId> {
    match ev {
        A11yEvent::FocusChanged(id)
        | A11yEvent::NameChanged(id)
        | A11yEvent::ValueChanged(id)
        | A11yEvent::StateChanged(id)
        | A11yEvent::SelectionChanged(id)
        | A11yEvent::Created(id)
        | A11yEvent::Reordered(id)
        | A11yEvent::RowExpanded(id)
        | A11yEvent::RowCollapsed(id) => Some(*id),
        A11yEvent::ActiveDescendantChanged { container, .. } => Some(*container),
        A11yEvent::TextChanged { id, .. }
        | A11yEvent::CaretChanged { id, .. }
        | A11yEvent::SelectionTextChanged { id, .. }
        | A11yEvent::CompositionUpdated { id, .. }
        | A11yEvent::CompositionCommitted { id, .. } => Some(*id),
        A11yEvent::Destroyed(_) | A11yEvent::Announcement(_) => None,
    }
}

fn assert_bridge_contract(snap: &A11ySnapshot) {
    snap.validate().expect("published snapshot validates");
    for ev in &snap.events {
        if let Some(id) = event_node(ev) {
            assert!(
                snap.node(id).is_some(),
                "{ev:?} names a node outside the tree"
            );
        }
    }
}

#[test]
fn explicit_events_from_a_returning_widget_name_its_live_alias() {
    let mut ids = NodeIdMap::new();
    let (bg_id, dlg_id, ping_id) = (
        ids.id_for_key(A11yKey::widget("bg")),
        ids.id_for_key(A11yKey::widget("dlg")),
        ids.id_for_key(A11yKey::widget("ping")),
    );
    let presses = Rc::new(RefCell::new(0));
    let overlay = ModalOverlay::new(
        NodeId::next(),
        dlg_id,
        Rc::new(RefCell::new(true)),
        TestButton::new(bg_id, "Opener", Size::new(80.0, 32.0), presses),
        Pinger::new(ping_id),
    )
    .with_opener(bg_id);
    let mut app = App::with_id_map(Box::new(overlay), Theme::light(), ids);
    app.resize(Size::new(240.0, 160.0), 1.0);
    app.handle(key_down(Key::Escape));
    app.handle(key_down(Key::Char('o')));
    let live = app
        .a11y_snapshot()
        .focus
        .expect("reopened dialog focuses the pinger");
    assert_ne!(
        live, ping_id,
        "the retired id stays unpublished until release"
    );
    let _ = app.take_a11y_events();

    app.handle(key_down(Key::Enter));
    let snap = app.a11y_snapshot();
    assert_eq!(snap.events, vec![A11yEvent::StateChanged(live)]);
    assert_bridge_contract(&snap);
}
