//! These tests verify that a clipboard write from a widget the published build has no record of
//! drops. A container that catches a child's build panic leaves the widgets below the panic
//! unbuilt, so no lock check and no secure check saw them.

mod publisher_support;

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Event, EventCx,
    Handled, LayoutCx, NodeId, PaintCx, Size, Theme, Widget,
};
use publisher_support::{plain, queue_secret, writes_clipboard, Shared, PART_SIZE};

/// `Panicker` panics in its build while `armed` holds, and publishes nothing otherwise.
struct Panicker {
    id: NodeId,
    armed: Rc<Cell<bool>>,
}

/// `Catcher` places `inner` and catches a panic from its build.
struct Catcher {
    id: NodeId,
    inner: Column,
}

macro_rules! quiet_widget {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
            Handled::No
        }
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl Widget for Panicker {
    quiet_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        assert!(!self.armed.get(), "the panicker panics in its build");
        None
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Catcher {
    quiet_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let placed = catch_unwind(AssertUnwindSafe(|| b.build_child(&self.inner)));
        placed.ok().flatten()
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.inner]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.inner]
    }
}

/// `caught` mounts a catcher over a panicker and a plain field beside it, arms the panicker as
/// `armed` says and queues a secret write on the field. It gives what the next update returns.
fn caught(armed: bool) -> Vec<AppEffect> {
    let armed_now = Rc::new(Cell::new(false));
    let panicker = Panicker {
        id: NodeId::next(),
        armed: armed_now.clone(),
    };
    let decoy = plain(false);
    let queued: Shared<Vec<AppEffect>> = decoy.queued.clone();
    let catcher = Catcher {
        id: NodeId::next(),
        inner: Column::new().push(panicker).push(decoy),
    };
    let mut app = App::new(Box::new(catcher), Theme::light());
    armed_now.set(armed);
    queue_secret(&queued);
    app.update_root(|_, _| ())
}

#[test]
fn a_write_from_a_widget_the_build_never_reached_drops() {
    assert!(!writes_clipboard(&caught(true)), "an unbuilt widget wrote");
}

#[test]
fn a_write_from_the_same_widget_passes_once_the_build_reaches_it() {
    assert!(
        writes_clipboard(&caught(false)),
        "a built widget's write dropped"
    );
}
