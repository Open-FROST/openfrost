mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, SortDirection, Theme, Widget,
};
use table_support::{
    click_header, focus_table_body, key_press, mouse_down, mouse_up, move_pointer, row_node_at,
    sample_columns, table_node, SharedTable, TestModel, CMD_MODS, DATE_WIDTH, SHIFT_MODS, VIEWPORT,
};

const ALT_MODS: Mods = Mods {
    alt: true,
    ..Mods::NONE
};

struct SpyHost {
    id: NodeId,
    size: Size,
    last_pointer: Rc<Cell<Option<Handled>>>,
    bubbled_keys: Rc<Cell<usize>>,
    child: Box<dyn Widget>,
}

impl Widget for SpyHost {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.child.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            self.child.as_ref(),
        );
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(ev, Event::Key { down: true, .. }) {
            self.bubbled_keys.set(self.bubbled_keys.get() + 1);
            return Handled::No;
        }
        let rect = Rect::from_origin_size(Point::ZERO, self.size);
        let handled = cx.dispatch_child(rect, self.child.as_mut(), ev);
        self.last_pointer.set(Some(handled));
        handled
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

struct StatusFixture {
    app: App,
    tbl: Rc<RefCell<Table>>,
    activated: Rc<RefCell<Vec<usize>>>,
    menus: Rc<RefCell<Vec<(usize, Point)>>>,
    last_pointer: Rc<Cell<Option<Handled>>>,
    bubbled_keys: Rc<Cell<usize>>,
}

fn build_status_table(
    status: Option<&str>,
    activated: Rc<RefCell<Vec<usize>>>,
    menus: Rc<RefCell<Vec<(usize, Point)>>>,
) -> Rc<RefCell<Table>> {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(6, calls, sorts)),
    )
    .on_activate(move |row| activated.borrow_mut().push(row))
    .on_context_menu(move |row, pt| menus.borrow_mut().push((row, pt)));
    table.set_status(status.map(str::to_string));
    Rc::new(RefCell::new(table))
}

fn build_status_fixture(status: Option<&str>) -> StatusFixture {
    let activated = Rc::new(RefCell::new(Vec::new()));
    let menus = Rc::new(RefCell::new(Vec::new()));
    let tbl = build_status_table(status, activated.clone(), menus.clone());
    let (last_pointer, bubbled_keys) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(0)));
    let host = SpyHost {
        id: NodeId::next(),
        size: Size::ZERO,
        last_pointer: last_pointer.clone(),
        bubbled_keys: bubbled_keys.clone(),
        child: Box::new(SharedTable(tbl.clone())),
    };
    let mut app = App::new(Box::new(host), Theme::light());
    app.resize(VIEWPORT, 1.0);
    StatusFixture {
        app,
        tbl,
        activated,
        menus,
        last_pointer,
        bubbled_keys,
    }
}

#[test]
fn status_disables_all_body_keys_and_returns_unhandled() {
    let mut fx = build_status_fixture(Some("Loading"));
    focus_table_body(&mut fx.app);
    let keys = [
        (Key::Enter, Mods::NONE),
        (Key::Space, Mods::NONE),
        (Key::Space, CMD_MODS),
        (Key::Up, Mods::NONE),
        (Key::Down, Mods::NONE),
        (Key::Left, Mods::NONE),
        (Key::Right, Mods::NONE),
        (Key::Down, SHIFT_MODS),
        (Key::Home, Mods::NONE),
        (Key::End, Mods::NONE),
        (Key::PageUp, Mods::NONE),
        (Key::PageDown, Mods::NONE),
        (Key::Char('a'), CMD_MODS),
        (Key::Menu, Mods::NONE),
        (Key::F10, SHIFT_MODS),
    ];
    for (key, mods) in keys {
        fx.bubbled_keys.set(0);
        fx.app.handle(key_press(key, mods));
        assert_eq!(fx.bubbled_keys.get(), 1, "key {key:?} {mods:?}");
    }
    assert!(fx.tbl.borrow().selected().is_empty());
    assert!(fx.activated.borrow().is_empty());
    assert!(fx.menus.borrow().is_empty());
}

#[test]
fn status_disables_body_clicks_and_right_clicks() {
    let mut fx = build_status_fixture(Some("Loading"));
    let body_pt = Point::new(40.0, fx.tbl.borrow().header_height() + 12.0);
    for (btn, mods) in [
        (MouseButton::Left, Mods::NONE),
        (MouseButton::Left, CMD_MODS),
        (MouseButton::Left, SHIFT_MODS),
        (MouseButton::Right, Mods::NONE),
    ] {
        fx.last_pointer.set(None);
        fx.app.handle(mouse_down(body_pt, btn, mods));
        assert_eq!(fx.last_pointer.get(), Some(Handled::No), "{btn:?} {mods:?}");
    }
    assert!(fx.tbl.borrow().selected().is_empty());
    assert!(fx.menus.borrow().is_empty());
    assert_eq!(fx.app.focus(), None);
}

#[test]
fn status_disables_row_and_root_scroll_a11y_actions() {
    let mut fx = build_status_fixture(None);
    let snap0 = fx.app.a11y_snapshot();
    let tid = table_node(&snap0).id;
    let row0 = row_node_at(&snap0, 0).id;

    // Test both immediately after set_status (before republish) and after update_root.
    fx.tbl.borrow_mut().set_status(Some("Loading".to_string()));
    for row_action in [
        A11yAction::Select,
        A11yAction::Toggle,
        A11yAction::ScrollTo,
        A11yAction::Press,
        A11yAction::ShowMenu,
    ] {
        let res = fx.tbl.borrow_mut().perform_a11y(row0, row_action, None);
        assert_eq!(res, A11yResult::Unsupported);
    }
    let _ = fx.app.update_root(|_, _| ());
    for root_action in [A11yAction::ScrollTo, A11yAction::ScrollToRow(0)] {
        assert_eq!(
            fx.app.perform_a11y(tid, root_action, None).0,
            A11yResult::Unsupported
        );
    }
    assert!(fx.tbl.borrow().selected().is_empty());
    assert!(fx.activated.borrow().is_empty());
    assert!(fx.menus.borrow().is_empty());
}

#[test]
fn status_keeps_header_pointer_sort_and_resize_working() {
    let mut fx = build_status_fixture(Some("Loading"));
    click_header(&mut fx.app, 40.0);
    assert_eq!(
        fx.tbl.borrow().sort_state(),
        Some((0, SortDirection::Ascending))
    );

    let start = Point::new(DATE_WIDTH, 12.0);
    fx.app
        .handle(mouse_down(start, MouseButton::Left, Mods::NONE));
    move_pointer(&mut fx.app, DATE_WIDTH + 20.0, 12.0);
    fx.app.handle(mouse_up(
        Point::new(DATE_WIDTH + 20.0, 12.0),
        MouseButton::Left,
    ));
    assert_eq!(fx.tbl.borrow().column_widths()[0], DATE_WIDTH + 20.0);
}

#[test]
fn status_keeps_header_keyboard_and_a11y_commands_working() {
    let mut fx = build_status_fixture(Some("Loading"));
    fx.app.handle(key_press(Key::Tab, Mods::NONE));
    fx.app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(
        fx.tbl.borrow().sort_state(),
        Some((0, SortDirection::Ascending))
    );
    fx.app.handle(key_press(Key::Right, ALT_MODS));
    assert_eq!(fx.tbl.borrow().column_widths()[0], DATE_WIDTH + 16.0);

    let hdr0 = fx
        .app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.role == Role::ColumnHeader && n.table_info.and_then(|t| t.col) == Some(0))
        .expect("header 0")
        .id;
    let res = fx.app.perform_a11y(hdr0, A11yAction::Decrement, None).0;
    assert_eq!(res, A11yResult::Handled);
    assert_eq!(fx.tbl.borrow().column_widths()[0], DATE_WIDTH);
}
