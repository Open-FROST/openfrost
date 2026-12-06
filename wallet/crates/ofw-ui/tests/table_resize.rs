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

#[test]
fn modal_swallowing_release_ends_resize_drag_before_next_move() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    );
    let tbl = Rc::new(RefCell::new(table));
    let modal_open = Rc::new(RefCell::new(false));
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl.clone()))
        .push(ModalCard::new(
            NodeId::next(),
            modal_open.clone(),
            Rc::new(RefCell::new(0)),
        ));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    // Start dragging column 0 right edge and resize it from 100 to 130.
    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 130.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 130.0);

    // Open a modal that swallows the release, then close the modal.
    *modal_open.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());
    app.handle(mouse_up(Point::new(130.0, 12.0), MouseButton::Left));
    *modal_open.borrow_mut() = false;
    let _ = app.update_root(|_, _| ());

    // A plain pointer move after the modal closes must not continue resizing.
    move_pointer(&mut app, 210.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 130.0);
}

#[test]
fn focus_moving_away_during_drag_ends_resize() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    );
    let tbl = Rc::new(RefCell::new(table));
    let btn_id = NodeId::next();
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl.clone()))
        .push(TestButton::new(
            btn_id,
            "Other",
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(0)),
        ));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 125.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);

    assert!(app.set_focus(Some(btn_id)));
    move_pointer(&mut app, 200.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);
}

#[test]
fn window_focus_loss_during_drag_resets_cursor_and_edge_cursor_is_not_cached() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    // Every move over a resize edge emits ResizeCol without caching.
    let fx1 = move_pointer(&mut app, DATE_WIDTH, 12.0);
    let fx2 = move_pointer(&mut app, DATE_WIDTH + 1.0, 12.0);
    assert!(fx1.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));
    assert!(fx2.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));

    // Leaving the edge emits Default once.
    let leave = move_pointer(&mut app, DATE_WIDTH + 40.0, 80.0);
    assert!(leave.contains(&AppEffect::SetCursor(Cursor::Default)));
    let body_again = move_pointer(&mut app, DATE_WIDTH + 45.0, 80.0);
    assert!(!body_again.contains(&AppEffect::SetCursor(Cursor::Default)));

    // Losing window focus during a drag ends the drag and resets the cursor.
    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 140.0, 12.0);
    let blur = app.handle(Event::FocusWindow(false));
    assert!(blur.contains(&AppEffect::SetCursor(Cursor::Default)));

    move_pointer(&mut app, 220.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 140.0);
}

#[test]
fn widening_last_column_stops_at_table_edge_and_stays_grabbable() {
    let cols = vec![
        Column {
            title: "Date".into(),
            width: 80.0,
            min_width: 0.0,
            align: Align::Left,
            sortable: true,
        },
        Column {
            title: "Label".into(),
            width: 100.0,
            min_width: 0.0,
            align: Align::Left,
            sortable: false,
        },
        Column {
            title: "Amount".into(),
            width: 80.0,
            min_width: 0.0,
            align: Align::Right,
            sortable: true,
        },
    ];
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(cols, Box::new(TestModel::generated(5, calls, sorts)));
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    // Drag the last column far past the 360-point table edge.
    app.handle(mouse_down(
        Point::new(260.0, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 600.0, 12.0);
    app.handle(mouse_up(Point::new(600.0, 12.0), MouseButton::Left));
    assert_eq!(tbl.borrow().column_widths(), vec![80.0, 100.0, 180.0]);

    // Grab the edge again near 360 and narrow the column back.
    let edge_x = VIEWPORT.w - 2.0;
    let hover = move_pointer(&mut app, edge_x, 12.0);
    assert!(hover.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));
    app.handle(mouse_down(
        Point::new(edge_x, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 300.0, 12.0);
    app.handle(mouse_up(Point::new(300.0, 12.0), MouseButton::Left));
    assert_eq!(tbl.borrow().column_widths()[2], 180.0 - (edge_x - 300.0));
}

#[test]
fn extreme_and_zero_column_widths_clamp_and_validate() {
    let cols = vec![
        Column {
            title: "Huge A".into(),
            width: f32::MAX,
            min_width: f32::MAX,
            align: Align::Left,
            sortable: true,
        },
        Column {
            title: "Huge B".into(),
            width: f32::MAX,
            min_width: 0.0,
            align: Align::Right,
            sortable: true,
        },
        Column {
            title: "Tiny".into(),
            width: 0.0,
            min_width: 0.0,
            align: Align::Left,
            sortable: false,
        },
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
            .then(|| self.child.build_a11y(b))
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
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    );
    let tbl = Rc::new(RefCell::new(table));
    let visible = Rc::new(RefCell::new(true));
    let host = HideableHost {
        id: NodeId::next(),
        visible: visible.clone(),
        child: Box::new(SharedTable(tbl.clone())),
    };
    let mut app = App::new(Box::new(host), Theme::light());
    app.resize(VIEWPORT, 1.0);

    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 135.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 135.0);

    // Drop the table from the tree during the drag, release, then show the table again.
    *visible.borrow_mut() = false;
    let _ = app.update_root(|_, _| ());
    app.handle(mouse_up(Point::new(135.0, 12.0), MouseButton::Left));
    *visible.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());

    move_pointer(&mut app, 210.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 135.0);
}
