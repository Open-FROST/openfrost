//! These tests verify that a cursor reset raised during an event wins over a cursor a widget chose
//! in that event. A capture that ends and a window that loses focus leave the default cursor.

mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Cursor,
    Event, EventCx, Handled, LayoutCx, Mods, MouseButton, NodeId, PaintCx, Point, Role, Size,
    States, Theme, Widget,
};
use table_support::{
    mouse_down, mouse_up, move_pointer, sample_columns, SharedTable, TestModel, DATE_WIDTH,
};

const PART_SIZE: Size = Size::new(360.0, 40.0);

/// `Thief` is a focusable button that queues a focus request for itself while `armed` is set.
struct Thief {
    id: NodeId,
    armed: Rc<Cell<bool>>,
}

/// `Shaper` sets the column resize cursor on every event and captures the pointer on a press.
struct Shaper {
    id: NodeId,
}

macro_rules! leaf_widget {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
        fn children(&self) -> Vec<&dyn Widget> {
            Vec::new()
        }
        fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
            Vec::new()
        }
    };
}

impl Widget for Thief {
    leaf_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, "Thief", b.bounds(PART_SIZE));
        node.states = States::FOCUSABLE;
        Some(b.add_leaf(node))
    }
    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.armed.take().then_some(Some(self.id))
    }
}

impl Widget for Shaper {
    leaf_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(ev, Event::MouseDown { .. }) {
            cx.capture_pointer(self.id);
        }
        cx.set_cursor(Cursor::ResizeCol);
        Handled::Yes
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
}

fn cursors(effects: &[AppEffect]) -> Vec<Cursor> {
    effects
        .iter()
        .filter_map(|fx| match fx {
            AppEffect::SetCursor(cursor) => Some(*cursor),
            _ => None,
        })
        .collect()
}

#[test]
fn resize_drag_whose_capture_drops_mid_move_ends_at_the_default_cursor() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(5, calls, sorts);
    let tbl = Rc::new(RefCell::new(Table::new(sample_columns(), Box::new(model))));
    let armed = Rc::new(Cell::new(false));
    let thief = Thief {
        id: NodeId::next(),
        armed: armed.clone(),
    };
    let root = Column::new().push_flex(1.0, SharedTable(tbl)).push(thief);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);
    let edge = Point::new(DATE_WIDTH, 12.0);
    let down = app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    assert_eq!(cursors(&down), vec![Cursor::ResizeCol]);

    // The move still drags, but focus leaves the header during it and the capture drops.
    armed.set(true);
    let fx = move_pointer(&mut app, 220.0, 200.0);
    assert_eq!(cursors(&fx), vec![Cursor::Default]);
}

fn shaper_app() -> App {
    let mut app = App::new(Box::new(Shaper { id: NodeId::next() }), Theme::light());
    let fx = move_pointer(&mut app, 10.0, 10.0);
    assert_eq!(cursors(&fx), vec![Cursor::ResizeCol]);
    app
}

#[test]
fn window_blur_resets_the_cursor_a_widget_sets_during_it() {
    let mut app = shaper_app();
    let fx = app.handle(Event::FocusWindow(false));
    assert_eq!(cursors(&fx), vec![Cursor::Default]);
}

#[test]
fn release_that_ends_a_capture_resets_the_cursor_a_widget_sets_during_it() {
    let mut app = shaper_app();
    let at = Point::new(10.0, 10.0);
    let down = app.handle(mouse_down(at, MouseButton::Left, Mods::NONE));
    assert!(cursors(&down).is_empty());
    let fx = app.handle(mouse_up(at, MouseButton::Left));
    assert_eq!(cursors(&fx), vec![Cursor::Default]);
}

#[test]
fn blur_that_resets_a_cursor_the_host_never_saw_sends_no_cursor() {
    let mut app = App::new(Box::new(Shaper { id: NodeId::next() }), Theme::light());
    let fx = app.handle(Event::FocusWindow(false));
    assert!(cursors(&fx).is_empty());
}
