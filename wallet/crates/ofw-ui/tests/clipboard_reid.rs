//! These tests verify that a widget cannot move a node off the id the builder assigned it. A
//! secure field re-id'd through `node_mut` keeps its publisher secure on every write path.

mod publisher_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, LayoutCx, NodeId, PaintCx, Role, Size, Theme, Widget,
};
use publisher_support::{
    echo, escape, node, plain, queue_secret, shared, writes_clipboard, Echo, Shared, PART_SIZE,
    SECRET,
};

/// `ReId` publishes a secure field under `assigned`, then moves it onto `moved` through
/// `node_mut`. It writes `SECRET` on every event it gets. Its child publishes no node and answers
/// `Escape` with a clipboard write.
struct ReId {
    id: NodeId,
    assigned: NodeId,
    moved: NodeId,
    queued: Shared<Vec<AppEffect>>,
    child: Echo,
}

impl Widget for ReId {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(self, SECRET.into());
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let live = b.add_leaf(node(self.assigned, Role::SecureTextField, b));
        if let Some(field) = b.node_mut(live) {
            field.id = self.moved;
        }
        Some(live)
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

/// `reid` builds a `ReId` that moves its field from a fresh id onto its own id.
fn reid() -> ReId {
    let id = NodeId::next();
    ReId {
        id,
        assigned: NodeId::next(),
        moved: id,
        queued: shared(Vec::new()),
        child: echo(false),
    }
}

/// `beside` puts a quiet focused plain field before `widget`.
fn beside(widget: ReId) -> App {
    let quiet = plain(false);
    let focus = quiet.id;
    let root = Column::new().push(quiet).push(widget);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(focus)).0);
    app
}

#[test]
fn node_moved_through_node_mut_keeps_its_assigned_id() {
    let widget = reid();
    let (assigned, moved) = (widget.assigned, widget.moved);
    let app = beside(widget);
    let snapshot = app.a11y_snapshot();
    let field = snapshot
        .node(assigned)
        .expect("field under its assigned id");
    assert_eq!(field.role, Role::SecureTextField);
    assert!(snapshot.node(moved).is_none());
}

#[test]
fn secure_field_moved_through_node_mut_cannot_write() {
    let widget = reid();
    let (id, queued, escapes) = (
        widget.id,
        widget.queued.clone(),
        widget.child.escapes.clone(),
    );
    let mut app = beside(widget);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    assert!(!writes_clipboard(
        &app.deliver_to(id, Event::MenuCommand(1)).1
    ));
    assert!(!writes_clipboard(&app.handle(escape())));
    assert_eq!(escapes.get(), 0);
}
