mod common;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::{ModalCard, TestButton};
use ofw_ui::widgets::table::{Align, Column, Table};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column as FlexColumn, Cursor,
    Event, EventCx, Handled, LayoutCx, Mods, MouseButton, NodeId, PaintCx, Point, Rect, Size,
    Theme, Widget,
};
use table_support::{
    make_app, mouse_down, mouse_up, move_pointer, sample_columns, SharedTable, TestModel,
    DATE_WIDTH, VIEWPORT,
};

fn sample_table() -> Table {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    )
}

#[test]
fn modal_swallowing_release_ends_resize_drag_before_next_move() {
    let tbl = Rc::new(RefCell::new(sample_table()));
    let modal_open = Rc::new(RefCell::new(false));
    let modal = ModalCard::new(NodeId::next(), modal_open.clone(), Rc::new(RefCell::new(0)));
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl.clone()))
        .push(modal);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    let hdr = app.focus().expect("header focused");
    move_pointer(&mut app, 130.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 130.0);

    *modal_open.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());
    app.handle(mouse_up(Point::new(130.0, 12.0), MouseButton::Left));
    *modal_open.borrow_mut() = false;
    let _ = app.update_root(|_, _| ());

    // Restore header focus so capture loss alone decides whether the drag stopped.
    assert!(app.set_focus(Some(hdr)).0);
    move_pointer(&mut app, 210.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 130.0);
}

fn col_spec(title: &str, width: f32, min_width: f32, align: Align, sortable: bool) -> Column {
    Column {
        title: title.into(),
        width,
        min_width,
        align,
        sortable,
    }
}

#[test]
fn focus_moving_away_during_drag_ends_resize() {
    let tbl = Rc::new(RefCell::new(sample_table()));
    let btn_id = NodeId::next();
    let btn = TestButton::new(
        btn_id,
        "Other",
        Size::new(80.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl.clone()))
        .push(btn);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    move_pointer(&mut app, 125.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);

    assert!(app.set_focus(Some(btn_id)).0);
    move_pointer(&mut app, 200.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);
}

#[test]
fn window_focus_loss_during_drag_resets_cursor_and_edge_cursor_deduplicates() {
    let (mut app, tbl) = make_app(sample_table(), VIEWPORT, 1.0);

    // Moving onto a resize edge emits ResizeCol once and does not flicker on repeat moves.
    let fx1 = move_pointer(&mut app, DATE_WIDTH, 12.0);
    let fx2 = move_pointer(&mut app, DATE_WIDTH + 1.0, 12.0);
    assert!(fx1.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));
    assert!(!fx2.iter().any(|fx| matches!(fx, AppEffect::SetCursor(_))));

    // Leaving the edge emits Default once.
    let leave = move_pointer(&mut app, DATE_WIDTH + 40.0, 80.0);
    assert!(leave.contains(&AppEffect::SetCursor(Cursor::Default)));
    let body_again = move_pointer(&mut app, DATE_WIDTH + 45.0, 80.0);
    assert!(!body_again.contains(&AppEffect::SetCursor(Cursor::Default)));

    // Losing window focus during a drag ends the drag and resets the cursor.
    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    move_pointer(&mut app, 140.0, 12.0);
    let blur = app.handle(Event::FocusWindow(false));
    assert!(blur.contains(&AppEffect::SetCursor(Cursor::Default)));

    move_pointer(&mut app, 220.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 140.0);
}

fn drag_header_edge(app: &mut App, from_x: f32, to_x: f32) {
    let start = Point::new(from_x, 12.0);
    app.handle(mouse_down(start, MouseButton::Left, Mods::NONE));
    move_pointer(app, to_x, 12.0);
    app.handle(mouse_up(Point::new(to_x, 12.0), MouseButton::Left));
}

#[test]
fn widening_last_column_stops_at_table_edge_and_stays_grabbable() {
    let cols = vec![
        col_spec("Date", 80.0, 0.0, Align::Left, true),
        col_spec("Label", 100.0, 0.0, Align::Left, false),
        col_spec("Amount", 80.0, 0.0, Align::Right, true),
    ];
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(cols, Box::new(TestModel::generated(5, calls, sorts)));
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    // Drag the last column far past the 360-point table edge.
    drag_header_edge(&mut app, 260.0, 600.0);
    assert_eq!(tbl.borrow().column_widths(), vec![80.0, 100.0, 180.0]);

    // Grab the edge again near 360 and narrow the column back.
    let edge_x = VIEWPORT.w - 2.0;
    assert!(move_pointer(&mut app, edge_x, 12.0).contains(&AppEffect::SetCursor(Cursor::ResizeCol)));
    drag_header_edge(&mut app, edge_x, 300.0);
    assert_eq!(tbl.borrow().column_widths()[2], 180.0 - (edge_x - 300.0));
}

#[test]
fn extreme_and_zero_column_widths_clamp_and_validate() {
    let cols = vec![
        col_spec("Huge A", f32::MAX, f32::MAX, Align::Left, true),
        col_spec("Huge B", f32::MAX, 0.0, Align::Right, true),
        col_spec("Tiny", 0.0, 0.0, Align::Left, false),
    ];
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(cols, Box::new(TestModel::generated(3, calls, sorts)));
    let (app, tbl) = make_app(table, VIEWPORT, 1.0);

    let widths = tbl.borrow().column_widths();
    assert!(widths.iter().all(|w| w.is_finite() && *w >= 16.0));
    assert_eq!(widths[2], 16.0);
    app.a11y_snapshot()
        .validate()
        .expect("huge column widths produce valid snapshot");
}

struct HideableHost {
    id: NodeId,
    visible: Rc<RefCell<bool>>,
    child: Box<dyn Widget>,
}

impl Widget for HideableHost {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        if *self.visible.borrow() {
            let _ = self.child.layout(cx, max);
        }
        max
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !*self.visible.borrow() {
            return Handled::No;
        }
        cx.dispatch_child(Rect::ZERO, self.child.as_mut(), ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.visible
            .borrow()
            .then(|| b.build_child(self.child.as_ref()))
            .flatten()
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.visible
            .borrow()
            .then_some(self.child.as_ref())
            .into_iter()
            .collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        let child: &mut dyn Widget = self.child.as_mut();
        self.visible.borrow().then_some(child).into_iter().collect()
    }
}

#[test]
fn hiding_table_during_drag_ends_resize() {
    let tbl = Rc::new(RefCell::new(sample_table()));
    let visible = Rc::new(RefCell::new(true));
    let host = HideableHost {
        id: NodeId::next(),
        visible: visible.clone(),
        child: Box::new(SharedTable(tbl.clone())),
    };
    let mut app = App::new(Box::new(host), Theme::light());
    app.resize(VIEWPORT, 1.0);

    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    let hdr = app.focus().expect("header focused");
    move_pointer(&mut app, 135.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 135.0);

    *visible.borrow_mut() = false;
    let _ = app.update_root(|_, _| ());
    app.handle(mouse_up(Point::new(135.0, 12.0), MouseButton::Left));
    *visible.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());

    // Restore header focus so capture loss alone decides whether the drag stopped.
    assert!(app.set_focus(Some(hdr)).0);
    move_pointer(&mut app, 210.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 135.0);
}
