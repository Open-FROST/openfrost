//! These tests verify that an id no key names follows the rule of keys. Each time its node hides
//! and returns before the bridge releases it, the node gets one new live id. Every earlier id of
//! the node resolves to that id.

mod place_support;
mod publisher_support;

use ofw_ui::{App, Column, NodeId, Role, Theme, Widget};
use place_support::ear;

/// `shown` builds a column that holds one focusable button published under `raw`.
fn shown(raw: NodeId) -> Box<dyn Widget> {
    Box::new(Column::new().push(ear(Some(raw))))
}

/// `button` gives the id the button carries in `app`'s snapshot.
fn button(app: &App) -> NodeId {
    let snap = app.a11y_snapshot();
    let node = snap.nodes.iter().find(|node| node.role == Role::Button);
    node.map(|node| node.id).expect("the button is published")
}

/// `hide_and_show` hides the button for one publish, shows it again and gives its new id.
fn hide_and_show(app: &mut App, raw: NodeId) -> NodeId {
    let _ = app.set_root(Box::new(Column::new()));
    let _ = app.set_root(shown(raw));
    button(app)
}

#[test]
fn every_id_a_keyless_node_published_names_it_after_a_second_hide() {
    let raw = NodeId::next();
    let mut app = App::new(shown(raw), Theme::light());
    assert_eq!(button(&app), raw);
    let alias = hide_and_show(&mut app, raw);
    assert_ne!(alias, raw, "a retired id came back before its release");
    let live = hide_and_show(&mut app, raw);
    for held in [raw, alias] {
        let _ = app.set_focus(None);
        assert!(app.set_focus(Some(held)).0, "an earlier id lost the node");
        assert_eq!(app.focus(), Some(live));
    }
}
