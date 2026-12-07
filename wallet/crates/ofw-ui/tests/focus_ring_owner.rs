//! These tests verify that the focus ring goes around the widget that owns the focused node, and
//! never around an ancestor whose id names that node. A widget whose id differs from its node gets
//! the ring from the node's own bounds. A widget that containers paint through `paint_child` knows
//! it holds focus.

mod common;
mod place_support;
mod publisher_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::{ModalOverlay, TestBox};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Column, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};
use place_support::{ear, Ear};
use publisher_support::node;

/// This color is the light theme's focus ring.
const RING: u32 = 0xFF10_2F3B;

/// `HEIGHT` is the height of the window, in pixels at scale 1.
const HEIGHT: u32 = 140;

/// `INSET` is where a `Frame` puts its child.
const INSET: Point = Point::new(20.0, 40.0);

/// `FRAME` is the size of a `Frame`.
const FRAME: Size = Size::new(200.0, 100.0);

/// `Frame` places and paints its child at `INSET`. Its id may name the child's node.
struct Frame {
    id: NodeId,
    child: Ear,
}

impl Widget for Frame {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let _ = self.child.layout(cx, max);
        FRAME
    }
    fn paint(&self, cx: &mut PaintCx) {
        let size = publisher_support::PART_SIZE;
        cx.paint_child(Rect::new(INSET.x, INSET.y, size.w, size.h), &self.child);
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.with_origin(INSET, |b| {
            let _ = b.build_child(&self.child);
        });
        None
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

/// `ringed_rows` mounts `root`, focuses `node` and gives a probe that tells whether the pixel at
/// x 60 and row `y` is the focus ring.
fn ringed_rows(root: Column, node: NodeId) -> impl Fn(u32) -> bool {
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(220.0, HEIGHT as f32), 1.0);
    assert!(app.set_focus(Some(node)).0, "the publisher took no focus");
    let canvas = app.render();
    let column: Vec<u32> = (0..HEIGHT).map(|y| canvas.pixel(60, y)).collect();
    move |y| column[y as usize] == RING
}

#[test]
fn a_column_whose_id_names_its_childs_focused_node_gets_no_ring() {
    let node = NodeId::next();
    let outer = Column::new()
        .with_id(node)
        .padding(20.0)
        .push(ear(Some(node)));
    let ringed = ringed_rows(Column::new().push(outer), node);
    // The child covers y 20 to 52 and the column y 0 to 72. A ring sits outside its control.
    assert!(ringed(53), "the publisher has no ring below it");
    assert!(!ringed(73), "the column around it got the ring");
}

#[test]
fn a_frame_whose_id_names_its_childs_focused_node_gets_no_ring() {
    let node = NodeId::next();
    let frame = Frame {
        id: node,
        child: ear(Some(node)),
    };
    let ringed = ringed_rows(Column::new().push(frame), node);
    // The child covers y 40 to 72 and the frame y 0 to 100.
    assert!(ringed(73), "the publisher has no ring below it");
    assert!(!ringed(101), "the frame around it got the ring");
}

/// `Painter` publishes a focusable button under its id and records, as it paints, whether it holds
/// focus.
struct Painter {
    id: NodeId,
    focused: Rc<Cell<bool>>,
}

impl Widget for Painter {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        publisher_support::PART_SIZE
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.focused.set(cx.is_focused(self.id));
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut button = node(self.id, Role::Button, b);
        button.states = States::FOCUSABLE;
        Some(b.add_leaf(button))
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

#[test]
fn a_widget_in_a_column_inside_an_open_dialog_paints_as_focused() {
    let (id, focused) = (NodeId::next(), Rc::new(Cell::new(false)));
    let painter = Painter {
        id,
        focused: focused.clone(),
    };
    let background = TestBox::decoration(NodeId::next(), Size::new(40.0, 20.0));
    let open = Rc::new(RefCell::new(true));
    let column = Column::new().push(painter);
    let overlay = ModalOverlay::new(NodeId::next(), NodeId::next(), open, background, column);
    let mut app = App::new(Box::new(overlay), Theme::light());
    app.resize(Size::new(220.0, 140.0), 1.0);
    assert!(app.set_focus(Some(id)).0, "the painter took no focus");
    let _ = app.render();
    assert!(focused.get(), "the painter painted as if it held no focus");
}
