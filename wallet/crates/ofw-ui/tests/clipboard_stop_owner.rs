//! These tests verify that a widget whose focus stop is a secure field stays secure when a child
//! publishes that field. Keys for the stop go to the widget that declares it. A sibling that takes
//! the live id of a cached stop's key locks the window. The duplicate node leaves the id map alone.

mod lock_support;
mod owner_support;
mod publisher_support;
mod secret_support;

use lock_support::{assert_input_dropped, assert_locked};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Role, Size, Theme, Widget,
};
use owner_support::{boxed_owner, column, Owner};
use publisher_support::{
    field, node, plain, queue_secret, shared, writes_clipboard, Plain, Shared, Slot, PART_SIZE,
};

/// `Trailing` publishes a plain text node under the id of `key`.
struct Trailing {
    id: NodeId,
    key: A11yKey,
}

impl Widget for Trailing {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let id = b.id_for_key(self.key.clone());
        Some(b.add_leaf(node(id, Role::Text, b)))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `realias` mounts `cached()` after a quiet focused field and hides it for one publish, so its
/// ids retire. It then shows it again, with a `Trailing` node on `trailing` after it when given,
/// and returns the effects of that update. The cached widget's ids move onto aliases, and the
/// trailing node reuses the alias of its key.
fn realias(
    trailing: Option<&A11yKey>,
    id_map: NodeIdMap,
    cached: impl Fn() -> Box<dyn Widget>,
) -> Realiased {
    let quiet = NodeId::next();
    let mut app = App::with_id_map(column(quiet, vec![cached()]), Theme::light(), id_map);
    assert!(app.set_focus(Some(quiet)).0);
    let _ = app.set_root(column(quiet, Vec::new()));
    let mut widgets = vec![cached()];
    if let Some(key) = trailing {
        let id = NodeId::next();
        let key = key.clone();
        widgets.push(Box::new(Trailing { id, key }));
    }
    let fx = app.set_root(column(quiet, widgets));
    (app, fx)
}

type Realiased = (App, Vec<AppEffect>);

/// `owner_app` mounts a quiet focused plain field and an `Owner` whose stop takes the id of a
/// widget key. It returns the owner's id and queue.
fn owner_app() -> (App, NodeId, Shared<Vec<AppEffect>>) {
    let mut id_map = NodeIdMap::new();
    let stop = id_map.id_for_key(A11yKey::widget("pw"));
    let owner = Owner {
        id: NodeId::next(),
        stop,
        queued: shared(Vec::new()),
        child: field(Slot::Id(stop)),
    };
    let (id, queued) = (owner.id, owner.queued.clone());
    let quiet = plain(false);
    let focus = quiet.id;
    let root = Column::new().push(quiet).push(owner);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), id_map);
    assert!(app.set_focus(Some(focus)).0);
    (app, id, queued)
}

#[test]
fn owner_of_a_secure_stop_its_child_publishes_cannot_write_from_its_queue() {
    let (mut app, _, queued) = owner_app();
    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn owner_of_a_secure_stop_its_child_publishes_cannot_write_through_deliver_to() {
    let (mut app, id, _) = owner_app();
    let (handled, fx) = app.deliver_to(id, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn owner_of_a_stop_whose_key_a_sibling_builds_on_cannot_write() {
    let key = A11yKey::widget("pw");
    let mut id_map = NodeIdMap::new();
    let stop = id_map.id_for_key(key.clone());
    let (id, queued) = (NodeId::next(), shared(Vec::new()));
    // The owner queues the secret each time it is built, so the update that shows it again carries
    // the write.
    let owner = || -> Box<dyn Widget> {
        queue_secret(&queued);
        Box::new(Owner {
            id,
            stop,
            queued: queued.clone(),
            child: field(Slot::Id(stop)),
        })
    };
    let (mut app, fx) = realias(Some(&key), id_map, owner);
    assert!(!writes_clipboard(&fx));
    assert_locked(&app);
    assert_input_dropped(&mut app, &[id, stop]);
}

/// `assert_owner_blocked` checks that `fx` and a write the owner makes through `deliver_to` carry
/// no clipboard write. The owner's node is the only group in the tree.
fn assert_owner_blocked(mut app: App, fx: &[AppEffect]) {
    assert!(!writes_clipboard(fx));
    let snap = app.a11y_snapshot();
    let live = snap.nodes.iter().find(|n| n.role == Role::Group);
    let live = live.expect("the owner's node").id;
    let (handled, fx) = app.deliver_to(live, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn owner_of_a_stop_its_child_rebuilds_through_the_key_cannot_write() {
    let key = A11yKey::widget("pw");
    let mut id_map = NodeIdMap::new();
    let stop = id_map.id_for_key(key.clone());
    let (id, queued) = (NodeId::next(), shared(Vec::new()));
    let owner = || -> Box<dyn Widget> {
        queue_secret(&queued);
        Box::new(Owner {
            id,
            stop,
            queued: queued.clone(),
            child: field(Slot::Key(key.clone())),
        })
    };
    let (app, fx) = realias(None, id_map, owner);
    assert_owner_blocked(app, &fx);
}

#[test]
fn widget_on_a_retired_keys_new_id_cannot_take_the_owners_stop() {
    let key = A11yKey::widget("pw");
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(key.clone());
    let (id, queued, quiet) = (NodeId::next(), shared(Vec::new()), NodeId::next());
    let owner = |stop| boxed_owner(id, stop, &queued, field(Slot::Id(raw)));
    let mut app = App::with_id_map(column(quiet, vec![owner(raw)]), Theme::light(), id_map);
    assert!(app.set_focus(Some(quiet)).0);
    let _ = app.set_root(column(quiet, Vec::new()));

    // The app takes the stop from the key again, and a plain field takes the key's new id too.
    let stop = app.id_for_key(key);
    let second = Box::new(Plain {
        id: stop,
        ..plain(false)
    });
    queue_secret(&queued);
    let fx = app.set_root(column(quiet, vec![owner(stop), second]));
    assert!(!writes_clipboard(&fx));
    assert_locked(&app);
    assert!(
        !app.set_focus(Some(stop)).0,
        "the owner's stop took plain focus"
    );
    assert_input_dropped(&mut app, &[id, stop]);
}

#[test]
fn cached_field_and_a_sibling_on_its_key_lock_the_window() {
    let key = A11yKey::widget("pw");
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(key.clone());
    let cached = || -> Box<dyn Widget> {
        Box::new(Plain {
            id: raw,
            ..plain(false)
        })
    };
    let (mut app, _) = realias(Some(&key), id_map, cached);
    assert_locked(&app);
    let _ = app.handle(Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(app.focus(), None, "Tab reached a widget");
    assert!(!app.set_focus(Some(raw)).0, "the cached field took focus");
}

/// `assert_rebuild_keeps_the_id_map` checks that a build of the locked tree leaves the id map as
/// it was. The lock retired the quiet field's id, so the first build moves that id onto an alias.
/// Each later build meets the duplicate again and must change nothing.
fn assert_rebuild_keeps_the_id_map(app: &mut App) {
    let _ = app.update_root(|_, _| ());
    let map = format!("{:?}", app.id_map());
    let _ = app.update_root(|_, _| ());
    let after = format!("{:?}", app.id_map());
    assert_eq!(after, map, "the duplicate changed the id map");
}

#[test]
fn duplicate_on_a_cached_fields_key_leaves_the_id_map_alone() {
    let key = A11yKey::widget("pw");
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(key.clone());
    let cached = move || -> Box<dyn Widget> {
        Box::new(Plain {
            id: raw,
            ..plain(false)
        })
    };
    let (mut app, _) = realias(Some(&key), id_map, cached);
    assert_locked(&app);
    let alias = app.id_map().lookup(&key);
    assert!(
        alias.is_some_and(|id| id != raw),
        "the key kept its retired id"
    );
    assert_rebuild_keeps_the_id_map(&mut app);

    let _ = app.set_root(column(NodeId::next(), vec![cached()]));
    assert!(!app.is_locked(), "the lock outlived the duplicate");
    assert_eq!(
        app.id_map().lookup(&key),
        alias,
        "the duplicate moved the key"
    );
    assert!(app.set_focus(Some(raw)).0, "the cached field took no focus");
    assert_eq!(app.focus(), alias);
}
