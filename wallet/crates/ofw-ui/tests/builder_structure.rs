//! These tests verify that only the builder shapes the tree and that `node_mut` reaches only the
//! nodes of the widget built now. No widget detaches a sealed child or turns a field plain, not
//! even the widget that published the field.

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

/// `Detacher` publishes a secure field with its child inside. Then it clears the field's children
/// and the child's parent through `node_mut`.
struct Detacher {
    id: NodeId,
    child: Echo,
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
        if let Some(node) = b.node_mut(field) {
            node.children.clear();
        }
        if let Some(node) = inner.and_then(|id| b.node_mut(id)) {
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

/// `Peeker` builds its child field through a direct call, so it publishes the field itself. Then
/// it tries to turn the field plain through `node_mut`.
struct Peeker {
    id: NodeId,
    inner: Field,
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
        let field = self.inner.build_a11y(b)?;
        if let Some(node) = b.node_mut(field) {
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

/// `detached_app` mounts a `Detacher` whose child publishes under the id of a widget key. It
/// returns the quiet field's id, the child node's id and the child's Escape count.
fn detached_app() -> (App, NodeId, NodeId, Rc<Cell<usize>>) {
    let mut id_map = NodeIdMap::new();
    let part = id_map.id_for_key(A11yKey::widget("part"));
    let child = Echo {
        id: NodeId::next(),
        node: part,
        escapes: Rc::new(Cell::new(0)),
    };
    let escapes = child.escapes.clone();
    let detacher = Detacher {
        id: NodeId::next(),
        child,
    };
    let quiet = NodeId::next();
    let app = mount(quiet, vec![Box::new(detacher)], id_map);
    (app, quiet, part, escapes)
}

#[test]
fn secure_field_cannot_detach_its_sealed_child() {
    let (mut app, _, part, escapes) = detached_app();
    assert!(app.a11y_snapshot().node(part).is_none());
    assert!(!writes_clipboard(&app.handle(escape())));
    assert_eq!(escapes.get(), 0);
}

#[test]
fn plain_widget_rebuilt_on_a_detached_childs_key_cannot_write() {
    let (mut app, quiet, part, _) = detached_app();
    let rebuilt = Plain {
        id: part,
        ..plain(false)
    };
    queue_secret(&rebuilt.queued);
    let fx = app.set_root(column(quiet, vec![Box::new(rebuilt)]));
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
fn container_that_builds_a_field_directly_cannot_turn_it_plain() {
    let echo = echo(false);
    let echo_node = echo.node;
    let inner = Field {
        child: Some(echo),
        ..field(Slot::Own)
    };
    let (id, queued) = (inner.id, inner.queued.clone());
    let peeker = Peeker {
        id: NodeId::next(),
        inner,
    };
    let mut app = mount(NodeId::next(), vec![Box::new(peeker)], NodeIdMap::new());
    assert_field_holds(&mut app, id, echo_node, &queued);
}
