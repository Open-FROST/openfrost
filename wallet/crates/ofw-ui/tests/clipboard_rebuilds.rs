//! These tests verify that no rebuild, root swap or borrowed id hides the widget that built a
//! secure field from the clipboard guard or the keyboard gate. No widget changes another's node.

mod publisher_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{A11yKey, App, AppEffect, Column, NodeId, NodeIdMap, Role, Theme, Widget};
use publisher_support::{
    echo, escape, field, plain, queue_secret, seed_key, writes_clipboard, Decoy, Field, Plain,
    Slot, Turner,
};

/// `mount` puts a quiet focused plain field with the id `quiet` before `widgets`.
fn mount(quiet: NodeId, widgets: Vec<Box<dyn Widget>>, id_map: NodeIdMap) -> App {
    let mut app = App::with_id_map(column(quiet, widgets), Theme::light(), id_map);
    assert!(app.set_focus(Some(quiet)).0);
    app
}

fn column(quiet: NodeId, widgets: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    let first = Column::new().push(Plain {
        id: quiet,
        ..plain(false)
    });
    Box::new(widgets.into_iter().fold(first, Column::push_boxed))
}

#[test]
fn set_root_that_removes_a_keyed_secure_field_drops_its_writes() {
    let quiet = NodeId::next();
    let secure = field(Slot::Key(seed_key()));
    let raw = secure.id;
    let mut app = mount(quiet, vec![Box::new(secure)], NodeIdMap::new());

    let hidden = Field {
        id: raw,
        ..field(Slot::Key(seed_key()))
    };
    hidden.shown.set(false);
    queue_secret(&hidden.queued);
    let fx = app.set_root(column(quiet, vec![Box::new(hidden)]));
    assert!(!writes_clipboard(&fx));
}

/// `stop_app` mounts a plain group whose secure focus stop takes the id `key` maps to. It returns
/// the quiet field's id and the group's `shown` flag.
fn stop_app(key: &A11yKey) -> (App, NodeId, std::rc::Rc<std::cell::Cell<bool>>) {
    let mut id_map = NodeIdMap::new();
    let stop = id_map.id_for_key(key.clone());
    let owner = Field {
        group: true,
        stops: vec![stop],
        ..field(Slot::Id(stop))
    };
    let shown = owner.shown.clone();
    let quiet = NodeId::next();
    (mount(quiet, vec![Box::new(owner)], id_map), quiet, shown)
}

/// `rebuild_on` swaps in a tree whose plain field on `id` queues a clipboard write.
fn rebuild_on(app: &mut App, quiet: NodeId, id: NodeId) -> Vec<AppEffect> {
    let rebuilt = Plain { id, ..plain(false) };
    queue_secret(&rebuilt.queued);
    app.set_root(column(quiet, vec![Box::new(rebuilt)]))
}

#[test]
fn plain_widget_rebuilt_on_a_secure_stops_key_cannot_write() {
    let key = A11yKey::widget("pw");
    let (mut app, quiet, _) = stop_app(&key);
    let id = app.id_for_key(key);
    assert!(!writes_clipboard(&rebuild_on(&mut app, quiet, id)));
}

#[test]
fn plain_widget_rebuilt_on_a_secure_stops_alias_cannot_write() {
    let key = A11yKey::widget("pw");
    let (mut app, quiet, shown) = stop_app(&key);
    let stop = app.id_for_key(key.clone());
    let _ = app.update_root(|_, _| shown.set(false));
    let _ = app.update_root(|_, _| shown.set(true));
    let alias = app.id_for_key(key);
    assert_ne!(alias, stop);
    assert!(!writes_clipboard(&rebuild_on(&mut app, quiet, alias)));
}

#[test]
fn widget_whose_id_names_another_widgets_secure_field_hides_no_publisher() {
    let mut id_map = NodeIdMap::new();
    let taken = id_map.id_for_key(seed_key());
    let secure = field(Slot::Key(seed_key()));
    let (events, queued) = (secure.events.clone(), secure.queued.clone());
    let decoy = Decoy {
        id: taken,
        stops: Vec::new(),
    };
    let widgets: Vec<Box<dyn Widget>> = vec![Box::new(secure), Box::new(decoy)];
    let mut app = mount(NodeId::next(), widgets, id_map);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    assert!(!writes_clipboard(&app.handle(escape())));
    assert_eq!(events.get(), 0);
}

#[test]
fn decoy_that_names_a_secure_field_as_its_stops_hides_no_publisher() {
    let mut id_map = NodeIdMap::new();
    let taken = id_map.id_for_key(seed_key());
    let child = echo(false);
    let (sealed, escapes) = (child.node, child.escapes.clone());
    let secure = Field {
        child: Some(child),
        ..field(Slot::Key(seed_key()))
    };
    let queued = secure.queued.clone();
    let decoy = Decoy {
        id: NodeId::next(),
        stops: vec![taken, sealed],
    };
    let widgets: Vec<Box<dyn Widget>> = vec![Box::new(secure), Box::new(decoy)];
    let mut app = mount(NodeId::next(), widgets, id_map);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    assert!(!writes_clipboard(&app.handle(escape())));
    assert_eq!(escapes.get(), 0);
}

#[test]
fn widget_cannot_change_another_widgets_node() {
    let target = plain(false);
    let id = target.id;
    let turner = Turner {
        id: NodeId::next(),
        target: id,
        role: Role::SecureTextField,
        reached: Rc::new(Cell::new(true)),
    };
    let reached = turner.reached.clone();
    let widgets: Vec<Box<dyn Widget>> = vec![Box::new(target), Box::new(turner)];
    let app = mount(NodeId::next(), widgets, NodeIdMap::new());

    assert!(!reached.get());
    let role = app.a11y_snapshot().node(id).map(|n| n.role);
    assert_eq!(role, Some(Role::TextField));
}
