//! These tests verify that only the builder shapes the tree and that `node_mut` reaches only the
//! nodes of the widget built now. It misses a child's nodes, so no container detaches a child's
//! sealed node or turns a child's field plain. `tests/own_node_edits.rs` covers a widget that edits
//! its own nodes.

mod lock_support;
mod publisher_support;
mod secret_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Role, Size, Theme, Widget,
};
use publisher_support::{
    echo, escape, field, node, plain, queue_secret, seed_key, writes_clipboard, Echo, Field, Plain,
    Shared, Slot, Turner, PART_SIZE,
};

/// `Detacher` publishes a secure field with its child inside. Then it tries to clear the parent
/// of the child's node through `node_mut`. `reached` tells whether `node_mut` returned it.
struct Detacher {
    id: NodeId,
    child: Echo,
    reached: Rc<Cell<bool>>,
}

impl Widget for Detacher {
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
        let mut inner = None;
        let field = b.with_node(node(self.id, Role::SecureTextField, b), |b| {
            inner = b.build_child(&self.child);
        });
        if let Some(node) = inner.and_then(|id| b.node_mut(id)) {
            self.reached.set(true);
            node.parent = None;
        }
        Some(field)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

/// `Peeker` places its child field through `build_child`. Then it tries to turn the field plain
/// through `node_mut`. `reached` tells whether `node_mut` returned it.
struct Peeker {
    id: NodeId,
    inner: Field,
    reached: Rc<Cell<bool>>,
}

impl Widget for Peeker {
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
        let field = b.build_child(&self.inner)?;
        if let Some(node) = b.node_mut(field) {
            self.reached.set(true);
            node.role = Role::TextField;
        }
        Some(field)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.inner]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.inner]
    }
}

/// `mount` puts a quiet focused plain field with the id `quiet` before `widgets`. A locked window
/// takes no focus, so the field stays unfocused then.
fn mount(quiet: NodeId, widgets: Vec<Box<dyn Widget>>, id_map: NodeIdMap) -> App {
    let mut app = App::with_id_map(column(quiet, widgets), Theme::light(), id_map);
    if !app.is_locked() {
        assert!(app.set_focus(Some(quiet)).0);
    }
    app
}

fn column(quiet: NodeId, widgets: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    let first = Column::new().push(Plain {
        id: quiet,
        ..plain(false)
    });
    Box::new(widgets.into_iter().fold(first, Column::push_boxed))
}

/// `Detached` is a mounted `Detacher` whose child publishes under the id of a widget key.
struct Detached {
    app: App,
    quiet: NodeId,
    part: NodeId,
    escapes: Rc<Cell<usize>>,
    reached: Rc<Cell<bool>>,
}

/// `detached_app` mounts a `Detacher` after a quiet field.
fn detached_app() -> Detached {
    let mut id_map = NodeIdMap::new();
    let part = id_map.id_for_key(A11yKey::widget("part"));
    let child = Echo {
        id: NodeId::next(),
        node: part,
        escapes: Rc::new(Cell::new(0)),
    };
    let (escapes, reached) = (child.escapes.clone(), Rc::new(Cell::new(false)));
    let detacher = Detacher {
        id: NodeId::next(),
        child,
        reached: reached.clone(),
    };
    let quiet = NodeId::next();
    let app = mount(quiet, vec![Box::new(detacher)], id_map);
    Detached {
        app,
        quiet,
        part,
        escapes,
        reached,
    }
}

#[test]
fn node_mut_misses_a_childs_node_so_a_secure_field_cannot_detach_it() {
    let mut d = detached_app();
    assert!(!d.reached.get(), "node_mut reached the child's node");
    assert!(d.app.a11y_snapshot().node(d.part).is_none());
    assert!(!writes_clipboard(&d.app.handle(escape())));
    assert_eq!(d.escapes.get(), 0);
}

#[test]
fn plain_widget_rebuilt_on_a_sealed_childs_key_cannot_write() {
    let mut d = detached_app();
    let rebuilt = Plain {
        id: d.part,
        ..plain(false)
    };
    queue_secret(&rebuilt.queued);
    let fx = d.app.set_root(column(d.quiet, vec![Box::new(rebuilt)]));
    assert!(!writes_clipboard(&fx));
}

/// `turned_app` mounts a field that holds an echo inside a group, and a `Turner` after it that
/// tries to turn the field plain. With `same_id` set, the turner answers the owner's id as its own.
/// It returns the field's id, the echo's id and the owner's queue.
fn turned_app(same_id: bool) -> (App, NodeId, NodeId, Shared<Vec<AppEffect>>) {
    let mut id_map = NodeIdMap::new();
    let taken = id_map.id_for_key(seed_key());
    let echo = echo(false);
    let echo_node = echo.node;
    let owner = Field {
        group: true,
        stops: vec![taken],
        child: Some(echo),
        ..field(Slot::Key(seed_key()))
    };
    let queued = owner.queued.clone();
    let blanker = Turner {
        id: if same_id { owner.id } else { NodeId::next() },
        target: taken,
        role: Role::TextField,
        reached: Rc::new(Cell::new(false)),
    };
    let widgets: Vec<Box<dyn Widget>> = vec![Box::new(owner), Box::new(blanker)];
    let app = mount(NodeId::next(), widgets, id_map);
    (app, taken, echo_node, queued)
}

/// `assert_field_holds` checks that `field` is still a secure field with its echo sealed, and that
/// its owner's queued write drops.
fn assert_field_holds(app: &mut App, field: NodeId, echo: NodeId, queued: &Shared<Vec<AppEffect>>) {
    let snap = app.a11y_snapshot();
    assert_eq!(
        snap.node(field).map(|n| n.role),
        Some(Role::SecureTextField)
    );
    assert!(snap.node(echo).is_none(), "the echo left the seal");
    queue_secret(queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn sibling_cannot_turn_a_secure_field_plain() {
    let (mut app, taken, echo, queued) = turned_app(false);
    assert_field_holds(&mut app, taken, echo, &queued);
}

#[test]
fn sibling_with_the_owners_id_locks_the_window() {
    let (mut app, _, _, queued) = turned_app(true);
    lock_support::assert_locked(&app);
    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn node_mut_misses_a_childs_field_so_its_container_cannot_turn_it_plain() {
    let echo = echo(false);
    let echo_node = echo.node;
    let inner = Field {
        child: Some(echo),
        ..field(Slot::Own)
    };
    let (id, queued) = (inner.id, inner.queued.clone());
    let reached = Rc::new(Cell::new(false));
    let peeker = Peeker {
        id: NodeId::next(),
        inner,
        reached: reached.clone(),
    };
    let mut app = mount(NodeId::next(), vec![Box::new(peeker)], NodeIdMap::new());
    assert!(!reached.get(), "node_mut reached the child's field");
    assert_field_holds(&mut app, id, echo_node, &queued);
}
