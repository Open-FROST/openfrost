mod common;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::TestButton;
use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, Column as FlexColumn, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Point, Rect, Size, Theme,
    Widget,
};
use table_support::{
    focus_table_body, key_press, make_app, sample_columns, SharedTable, TestModel, VIEWPORT,
};

const NAVY: u32 = 0xFF10_2F3B;

struct FixedSlot {
    id: NodeId,
    slot: Rc<Cell<Size>>,
    child: Box<dyn Widget>,
}

impl Widget for FixedSlot {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, _max: Size) -> Size {
        let s = self.slot.get();
        let _ = self.child.layout(cx, s);
        s
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.slot.get()),
            self.child.as_ref(),
        );
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(
            Rect::from_origin_size(Point::ZERO, self.slot.get()),
            self.child.as_mut(),
            ev,
        )
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(self.child.as_ref())
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.child.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}

#[test]
fn focused_body_with_offscreen_active_row_paints_body_focus_mark() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(20, calls, sorts);
    let (mut app, tbl) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
    let (hh, rh) = (tbl.borrow().header_height(), tbl.borrow().row_height());

    // Wheel active row 0 completely out of view, then Tab into the body.
    app.handle(Event::Scroll {
        dx: 0.0,
        dy: rh * 8.0,
        at: Point::new(40.0, hh + 20.0),
    });
    focus_table_body(&mut app);

    let canvas = app.render();
    assert_eq!(canvas.pixel(40, hh as u32), NAVY);
    assert_eq!(canvas.pixel(40, hh as u32 + 1), NAVY);
    assert_eq!(canvas.pixel(40, VIEWPORT.h as u32 - 1), NAVY);
    assert_eq!(canvas.pixel(0, hh as u32 + 20), NAVY);
}

#[test]
fn focus_stops_omit_body_when_zero_height_and_both_when_empty() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(5, calls, sorts);
    let tbl = Rc::new(RefCell::new(Table::new(sample_columns(), Box::new(model))));
    let slot = Rc::new(Cell::new(Size::new(360.0, 20.0)));
    let root = FixedSlot {
        id: NodeId::next(),
        slot: slot.clone(),
        child: Box::new(SharedTable(tbl.clone())),
    };
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(VIEWPORT, 1.0);

    let tbl_id = tbl.borrow().id();
    assert_eq!(tbl.borrow().focus_stops().len(), 1);
    assert!(!tbl.borrow().focus_stops().contains(&tbl_id));
    app.handle(key_press(Key::Tab, Mods::NONE));
    let hdr_focus = app.focus().expect("header stays focusable");
    assert_ne!(hdr_focus, tbl_id);
    app.handle(key_press(Key::Tab, Mods::NONE));
    assert_eq!(app.focus(), Some(hdr_focus));

    slot.set(Size::ZERO);
    let _ = app.update_root(|_, _| ());
    assert!(tbl.borrow().focus_stops().is_empty());
    assert_eq!(app.focus(), None);
}

#[test]
fn rebuilding_table_with_same_id_keeps_header_focus() {
    let mut ids = NodeIdMap::new();
    let table_id = ids.id_for_key(A11yKey::widget("tx-table"));
    let build = || {
        let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
        Table::new(
            sample_columns(),
            Box::new(TestModel::generated(5, calls, sorts)),
        )
        .with_id(table_id)
    };
    let mut app = App::with_id_map(Box::new(build()), Theme::light(), ids);
    app.resize(VIEWPORT, 1.0);
    app.handle(key_press(Key::Tab, Mods::NONE));
    let hdr_focus = app.focus().expect("header focused");
    assert_ne!(hdr_focus, table_id);

    let _ = app.set_root(Box::new(build()));
    assert_eq!(app.focus(), Some(hdr_focus));
    let snap = app.a11y_snapshot();
    assert_eq!(snap.focus, Some(hdr_focus));
    snap.validate().expect("rebuilt header-focused table valid");
}

#[test]
fn off_right_active_header_paints_right_edge_focus_mark() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(3, calls, sorts);
    let table = Table::new(sample_columns(), Box::new(model));
    let (mut app, _) = make_app(table, Size::new(24.0, 180.0), 1.0);

    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Right, Mods::NONE));
    app.handle(key_press(Key::Right, Mods::NONE));
    let canvas = app.render();
    assert_eq!(canvas.pixel(23, 10), NAVY);
    assert_eq!(canvas.pixel(22, 10), NAVY);
    assert_ne!(canvas.pixel(4, 0), NAVY);
}

#[test]
fn application_model_keys_never_take_table_node_ids() {
    let app_keys = [
        A11yKey::model("table-status", 1),
        A11yKey::model("table-header", 1).part("col-0"),
    ];
    for app_key in app_keys {
        let mut ids = NodeIdMap::new();
        let table_id = ids.id_for_key(A11yKey::widget("tx-table"));
        assert_eq!(table_id.raw(), 1);
        let other = ids.id_for_key(app_key);
        let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
        let empty = TestModel::generated(0, calls, sorts);
        let table = Table::new(sample_columns(), Box::new(empty)).with_id(table_id);
        let presses = Rc::new(RefCell::new(0));
        let button = TestButton::new(other, "Other", Size::new(80.0, 32.0), presses);
        let root = FlexColumn::new().push_flex(1.0, table).push(button);
        let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
        app.resize(VIEWPORT, 1.0);
        let snap = app.a11y_snapshot();
        snap.validate()
            .expect("application key keeps its own node id");
    }
}
