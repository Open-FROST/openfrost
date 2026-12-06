//! These tests verify that a widget whose focus stop is a secure field stays secure when a child
//! publishes that field. Keys for the stop go to the widget that declares it. A sibling that reuses
//! the alias a cached stop moved onto changes no stop's id.

mod publisher_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Role, Size, Theme, Widget,
};
use publisher_support::{
    field, node, plain, queue_secret, shared, writes_clipboard, Field, Plain, Shared, Slot,
    PART_SIZE, SECRET,
};

/// `Owner` declares `stop` as its focus stop, but its child publishes the stop's node through
/// `build_child`. It writes `SECRET` on every event it gets and drains its queue.
struct Owner {
    id: NodeId,
    stop: NodeId,
    queued: Shared<Vec<AppEffect>>,
    child: Field,
}

impl Widget for Owner {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.stop]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.with_node(node(self.id, Role::Group, b), |b| {
            let _ = b.build_child(&self.child);
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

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

/// `column` puts a quiet plain field with the id `quiet` before `widgets`.
fn column(quiet: NodeId, widgets: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    let first = Column::new().push(Plain {
        id: quiet,
        ..plain(false)
    });
    Box::new(widgets.into_iter().fold(first, Column::push_boxed))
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
fn owner_of_a_stop_whose_alias_a_sibling_reuses_cannot_write() {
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
    let (app, fx) = realias(Some(&key), id_map, owner);
    assert_owner_blocked(app, &fx);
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

fn boxed_owner(
    id: NodeId,
    stop: NodeId,
    queued: &Shared<Vec<AppEffect>>,
    child: Field,
) -> Box<dyn Widget> {
    let queued = queued.clone();
    Box::new(Owner {
        id,
        stop,
        queued,
        child,
    })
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
    assert!(
        !app.set_focus(Some(stop)).0,
        "the owner's stop took plain focus"
    );
    assert_owner_blocked(app, &fx);
}

#[test]
fn cached_field_whose_alias_a_sibling_reuses_keeps_its_focus_stop() {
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
    let alias = app.id_for_key(key);
    assert_ne!(alias, raw);

    let _ = app.handle(Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(app.focus(), Some(alias), "Tab skipped the cached field");
    assert!(app.set_focus(None).0);
    assert!(app.set_focus(Some(raw)).0);
    assert_eq!(app.focus(), Some(alias));
}
