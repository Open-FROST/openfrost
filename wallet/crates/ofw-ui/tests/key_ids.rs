//! These tests verify that a key has one live id. Every unreleased retired id of the key, and
//! each released id the map still knows, resolves to that id. A cached widget and a second
//! widget on its key therefore always meet on one id, however often the key hides.

mod owner_support;
mod publisher_support;

use ofw_ui::{A11yKey, App, AppEffect, Event, Handled, NodeId, NodeIdMap, Role, Theme};
use owner_support::{boxed_owner, column};
use publisher_support::{
    field, plain, queue_secret, shared, writes_clipboard, Plain, Shared, Slot,
};

/// `Cycle` tells how a test shows the owner again after a hide.
#[derive(Clone, Copy)]
struct Cycle {
    /// This flag makes the owner take its stop from the key again.
    rederive: bool,
    /// This flag makes the bridge release every pending id after each publish.
    release: bool,
}

/// `settle` releases every pending id when `cycle` asks for it.
fn settle(app: &mut App, cycle: Cycle) {
    if cycle.release {
        let pending = app.id_map().pending_release();
        app.release_destroyed_a11y(&pending);
    }
}

/// `two_hides` mounts an owner whose cached field holds the key's first id, then hides and shows
/// it twice. The last show puts a plain field on the key's id beside the owner. It returns the
/// app, the stop, the owner's id and the owner's queue, with the secret queued on the last show.
fn two_hides(cycle: Cycle) -> (App, NodeId, NodeId, Shared<Vec<AppEffect>>, Vec<AppEffect>) {
    let key = A11yKey::widget("pw");
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(key.clone());
    let (id, queued, quiet) = (NodeId::next(), shared(Vec::new()), NodeId::next());
    let owner = |stop| boxed_owner(id, stop, &queued, field(Slot::Id(raw)));
    let mut app = App::with_id_map(column(quiet, vec![owner(raw)]), Theme::light(), id_map);
    assert!(app.set_focus(Some(quiet)).0);
    let _ = app.set_root(column(quiet, Vec::new()));
    let stop = if cycle.rederive {
        app.id_for_key(key.clone())
    } else {
        raw
    };
    let _ = app.set_root(column(quiet, vec![owner(stop)]));
    settle(&mut app, cycle);
    let _ = app.set_root(column(quiet, Vec::new()));
    settle(&mut app, cycle);

    let stop = app.id_for_key(key);
    let second = Box::new(Plain {
        id: stop,
        ..plain(false)
    });
    queue_secret(&queued);
    let fx = app.set_root(column(quiet, vec![owner(stop), second]));
    (app, stop, id, queued, fx)
}

/// `live_owner` returns the id of the owner's node, the only group in the tree, or `owner` when
/// the tree holds no group.
fn live_owner(app: &App, owner: NodeId) -> NodeId {
    let snap = app.a11y_snapshot();
    let group = snap.nodes.iter().find(|n| n.role == Role::Group);
    group.map_or(owner, |n| n.id)
}

#[test]
fn widget_on_a_key_hidden_twice_cannot_take_the_owners_stop() {
    for rederive in [true, false] {
        for release in [false, true] {
            let (mut app, stop, owner, _, fx) = two_hides(Cycle { rederive, release });
            assert!(!writes_clipboard(&fx), "the owner's queued write passed");
            assert!(
                !app.set_focus(Some(stop)).0,
                "the owner's stop took plain focus"
            );
            assert!(!writes_clipboard(&app.handle(Event::Text("h".into()))));
            let (_, fx) = app.deliver_to(live_owner(&app, owner), Event::MenuCommand(1));
            assert!(!writes_clipboard(&fx), "the owner wrote through deliver_to");
        }
    }
}

#[test]
fn owner_whose_child_rebuilds_through_a_key_hidden_twice_cannot_write() {
    let key = A11yKey::widget("pw");
    let mut id_map = NodeIdMap::new();
    let stop = id_map.id_for_key(key.clone());
    let (id, queued, quiet) = (NodeId::next(), shared(Vec::new()), NodeId::next());
    let owner = || boxed_owner(id, stop, &queued, field(Slot::Key(key.clone())));
    let mut app = App::with_id_map(column(quiet, vec![owner()]), Theme::light(), id_map);
    assert!(app.set_focus(Some(quiet)).0);
    for _ in 0..2 {
        let _ = app.set_root(column(quiet, Vec::new()));
        let _ = app.set_root(column(quiet, vec![owner()]));
    }
    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    let (handled, fx) = app.deliver_to(live_owner(&app, id), Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}
