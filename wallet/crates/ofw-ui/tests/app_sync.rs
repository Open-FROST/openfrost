//! These tests hold what `App` does when it builds or rebuilds the tree outside input handling.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::TestButton;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, Theme, Widget,
};

/// `Courier` hands out effects queued from outside the widget, like a backend update would.
struct Courier {
    id: NodeId,
    queued: Rc<RefCell<Vec<AppEffect>>>,
}

impl Widget for Courier {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(40.0, 20.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let node = A11yNode::new(self.id, Role::Text, "", b.bounds(Size::new(40.0, 20.0)));
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn update_root_and_set_root_return_the_effects_widgets_queued() {
    let queued = Rc::new(RefCell::new(Vec::new()));
    let courier = |queued: &Rc<RefCell<Vec<AppEffect>>>| Courier {
        id: NodeId::next(),
        queued: queued.clone(),
    };
    let mut app = App::new(Box::new(courier(&queued)), Theme::light());
    let copy = AppEffect::Clipboard("bc1q".into());

    queued.borrow_mut().push(copy.clone());
    assert!(app.update_root(|_, _| ()).contains(&copy));

    queued.borrow_mut().push(copy.clone());
    assert!(app.set_root(Box::new(courier(&queued))).contains(&copy));
}

#[test]
fn the_first_snapshot_and_each_rebuild_use_a_laid_out_tree() {
    let button = NodeId::next();
    let make = |w: f32| {
        Column::new().push(TestButton::new(
            button,
            "Sign",
            Size::new(w, 32.0),
            Rc::new(RefCell::new(0)),
        ))
    };
    let mut app = App::new(Box::new(make(80.0)), Theme::light());
    let first = app.a11y_snapshot();
    assert_eq!(first.node(button).unwrap().bounds.w, 80.0);

    let _ = app.set_root(Box::new(make(120.0)));
    let rebuilt = app.a11y_snapshot();
    assert_eq!(rebuilt.node(button).unwrap().bounds.w, 120.0);
    assert!(rebuilt.revision > first.revision);
}
