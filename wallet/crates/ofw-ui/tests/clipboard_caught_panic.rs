//! These tests verify that a container which catches a panic from a child's build still publishes
//! its own nodes. The secure field it builds after the panic makes it secure, not the child. The
//! panic leaves no parent, origin or clip behind for the nodes built after it.

mod publisher_support;

use std::panic::{catch_unwind, AssertUnwindSafe};

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, LayoutCx, NodeId, PaintCx, Point, Rect, Role, Size, Theme, Widget,
};
use publisher_support::{
    node, plain, queue_secret, seed_key, shared, writes_clipboard, Shared, PART_SIZE,
};

/// `Panicker` panics whenever its nodes are built, inside a shifted origin, a clip and its own
/// secure field.
struct Panicker {
    id: NodeId,
}

/// `Catcher` builds its child through `build_child`, catches the child's panic and then publishes
/// its own secure field under a key. It drains its queue.
struct Catcher {
    id: NodeId,
    child: Panicker,
    queued: Shared<Vec<AppEffect>>,
}

impl Widget for Panicker {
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
        let field = node(self.id, Role::SecureTextField, b);
        b.with_origin(Point::new(0.0, 40.0), |b| {
            b.with_clip(Rect::new(0.0, 0.0, 4.0, 4.0), |b| {
                b.with_node(field, |_| panic!("child build panic"));
            });
        });
        None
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

impl Widget for Catcher {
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
        let caught = catch_unwind(AssertUnwindSafe(|| b.build_child(&self.child)));
        assert!(caught.is_err());
        let field = b.id_for_key(seed_key());
        Some(b.add_leaf(node(field, Role::SecureTextField, b)))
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

fn catcher() -> Catcher {
    Catcher {
        id: NodeId::next(),
        child: Panicker { id: NodeId::next() },
        queued: shared(Vec::new()),
    }
}

/// `mount` puts a quiet focused plain field before `widgets`.
fn mount(widgets: Vec<Box<dyn Widget>>) -> App {
    let quiet = plain(false);
    let focus = quiet.id;
    let root = widgets
        .into_iter()
        .fold(Column::new().push(quiet), Column::push_boxed);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(focus)).0);
    app
}

#[test]
fn container_that_catches_a_childs_build_panic_stays_the_publisher_of_its_field() {
    let catcher = catcher();
    let queued = catcher.queued.clone();
    let mut app = mount(vec![Box::new(catcher)]);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn plain_sibling_after_a_caught_build_panic_keeps_its_node_and_writes() {
    let catcher = catcher();
    let panicker = catcher.child.id;
    let sibling = plain(false);
    let (id, queued) = (sibling.id, sibling.queued.clone());
    let mut app = mount(vec![Box::new(catcher), Box::new(sibling)]);

    let snap = app.a11y_snapshot();
    let node = snap.node(id).expect("the sibling keeps its node");
    assert_ne!(node.parent, Some(panicker));
    assert_eq!(node.clip, None);
    queue_secret(&queued);
    assert!(writes_clipboard(&app.update_root(|_, _| ())));
}
