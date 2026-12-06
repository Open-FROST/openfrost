mod common;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::{PointerProbe, TestButton};
use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column as FlexColumn, Cursor,
    Event, EventCx, Handled, LayoutCx, Mods, MouseButton, NodeId, PaintCx, Point, Size, Theme,
    Widget,
};
use table_support::{
    mouse_down, mouse_up, move_pointer, sample_columns, SharedTable, TestModel, DATE_WIDTH,
};

fn build_table_with_sibling() -> (App, Rc<RefCell<Table>>, NodeId) {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(5, calls, sorts);
    let tbl = Rc::new(RefCell::new(Table::new(sample_columns(), Box::new(model))));
    let btn_id = NodeId::next();
    let btn = TestButton::new(
        btn_id,
        "Sibling",
        Size::new(360.0, 40.0),
        Rc::new(RefCell::new(0)),
    );
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl.clone()))
        .push(btn);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);
    (app, tbl, btn_id)
}

#[test]
fn pointer_probe_pressed_then_released_outside_resets_cursor() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(80.0, 32.0), points);
    let mut app = App::new(Box::new(FlexColumn::new().push(probe)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);

    let down_fx = app.handle(mouse_down(
        Point::new(10.0, 10.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    assert!(down_fx.contains(&AppEffect::SetCursor(Cursor::Pointer)));

    let drag_fx = move_pointer(&mut app, 150.0, 90.0);
    assert!(!drag_fx
        .iter()
        .any(|fx| matches!(fx, AppEffect::SetCursor(_))));

    let up_fx = app.handle(mouse_up(Point::new(150.0, 90.0), MouseButton::Left));
    assert!(up_fx.contains(&AppEffect::SetCursor(Cursor::Default)));
}

#[test]
fn moving_from_sortable_header_onto_sibling_resets_cursor_without_flicker() {
    let (mut app, _, _) = build_table_with_sibling();

    let first = move_pointer(&mut app, 30.0, 12.0);
    assert!(first.contains(&AppEffect::SetCursor(Cursor::Pointer)));
    let second = move_pointer(&mut app, 35.0, 12.0);
    assert!(!second
        .iter()
        .any(|fx| matches!(fx, AppEffect::SetCursor(_))));

    let onto_sibling = move_pointer(&mut app, 35.0, 200.0);
    assert!(onto_sibling.contains(&AppEffect::SetCursor(Cursor::Default)));
    let sibling_again = move_pointer(&mut app, 45.0, 200.0);
    assert!(!sibling_again
        .iter()
        .any(|fx| matches!(fx, AppEffect::SetCursor(_))));

    // Moving onto a resize edge and then blurring the window resets the cursor too.
    let on_edge = move_pointer(&mut app, DATE_WIDTH, 12.0);
    assert!(on_edge.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));
    let blur = app.handle(Event::FocusWindow(false));
    assert!(blur.contains(&AppEffect::SetCursor(Cursor::Default)));
}

#[test]
fn set_focus_during_resize_drag_resets_cursor_immediately() {
    let (mut app, tbl, btn_id) = build_table_with_sibling();
    let edge = Point::new(DATE_WIDTH, 12.0);
    let down_fx = app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    assert!(down_fx.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));

    let (changed, focus_fx) = app.set_focus(Some(btn_id));
    assert!(changed);
    assert!(focus_fx.contains(&AppEffect::SetCursor(Cursor::Default)));

    // Moving after focus loss neither drags nor emits a duplicate reset.
    let after = move_pointer(&mut app, 220.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], DATE_WIDTH);
    assert!(!after.contains(&AppEffect::SetCursor(Cursor::Default)));
}

#[test]
fn pointer_probe_pressed_then_released_immediately_outside_resets_cursor() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(80.0, 32.0), points);
    let mut app = App::new(Box::new(FlexColumn::new().push(probe)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);

    let down_fx = app.handle(mouse_down(
        Point::new(10.0, 10.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    assert!(down_fx.contains(&AppEffect::SetCursor(Cursor::Pointer)));
    let up_fx = app.handle(mouse_up(Point::new(150.0, 90.0), MouseButton::Left));
    assert!(up_fx.contains(&AppEffect::SetCursor(Cursor::Default)));
}

struct ExplicitReleaseProbe(NodeId);

impl Widget for ExplicitReleaseProbe {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(80.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => {
                cx.capture_pointer(self.0);
                cx.set_cursor(Cursor::Pointer);
            }
            Event::MouseDown {
                button: MouseButton::Right,
                ..
            } => cx.release_pointer(),
            _ => return Handled::No,
        }
        Handled::Yes
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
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
fn explicit_capture_release_resets_cursor() {
    let root = FlexColumn::new().push(ExplicitReleaseProbe(NodeId::next()));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);

    let pt = Point::new(10.0, 10.0);
    let down = app.handle(mouse_down(pt, MouseButton::Left, Mods::NONE));
    assert!(down.contains(&AppEffect::SetCursor(Cursor::Pointer)));

    let release = app.handle(mouse_down(pt, MouseButton::Right, Mods::NONE));
    assert!(release.contains(&AppEffect::SetCursor(Cursor::Default)));
}
