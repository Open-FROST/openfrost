//! These tests verify that a container which catches a panic from a child's build still publishes
//! its own nodes. The secure field it builds after the panic makes it secure, not the child.

mod publisher_support;

use std::panic::{catch_unwind, AssertUnwindSafe};

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, LayoutCx, NodeId, PaintCx, Role, Size, Theme, Widget,
};
use publisher_support::{
    node, plain, queue_secret, seed_key, shared, writes_clipboard, Shared, PART_SIZE,
};

/// `Panicker` panics whenever its nodes are built.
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
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        panic!("child build panic");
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

#[test]
fn container_that_catches_a_childs_build_panic_stays_the_publisher_of_its_field() {
    let catcher = Catcher {
        id: NodeId::next(),
        child: Panicker { id: NodeId::next() },
        queued: shared(Vec::new()),
    };
    let queued = catcher.queued.clone();
    let quiet = plain(false);
    let focus = quiet.id;
    let root = Column::new().push(quiet).push(catcher);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(focus)).0);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}
