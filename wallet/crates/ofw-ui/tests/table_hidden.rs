mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, Size, Theme, Widget,
};
use table_support::{
    a11y::header_nodes, focus_table_body, key_press, row_node_at, sample_columns, table_node,
    TestModel, SHIFT_MODS, VIEWPORT,
};

const ROW_ACTIONS: [A11yAction; 5] = [
    A11yAction::Select,
    A11yAction::Toggle,
    A11yAction::ScrollTo,
    A11yAction::Press,
    A11yAction::ShowMenu,
];

/// `Unpublished` lays out its table but skips the table's publish while `skip` is set, so a test
/// can act on row ids from before a layout change.
struct Unpublished {
    table: Rc<RefCell<Table>>,
    skip: Rc<Cell<bool>>,
}

impl Widget for Unpublished {
    fn id(&self) -> NodeId {
        self.table.borrow().id()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.table.borrow_mut().layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.table.borrow().paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.table.borrow_mut().event(cx, ev)
    }
    fn focusable(&self) -> bool {
        self.table.borrow().focusable()
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.table.borrow().focus_stops()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        (!self.skip.get()).then(|| self.table.borrow().build_a11y(b))?
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.table.borrow_mut().perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct Fixture {
    app: App,
    tbl: Rc<RefCell<Table>>,
    skip: Rc<Cell<bool>>,
    calls: Rc<RefCell<Vec<usize>>>,
}

fn fixture() -> Fixture {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let (on_press, on_menu) = (calls.clone(), calls.clone());
    let (cells, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(20, cells, sorts)),
    )
    .on_activate(move |row| on_press.borrow_mut().push(row))
    .on_context_menu(move |row, _| on_menu.borrow_mut().push(row));
    let tbl = Rc::new(RefCell::new(table));
    let skip = Rc::new(Cell::new(false));
    let root = Unpublished {
        table: tbl.clone(),
        skip: skip.clone(),
    };
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(VIEWPORT, 1.0);
    Fixture {
        app,
        tbl,
        skip,
        calls,
    }
}

fn hidden_sizes(tbl: &Rc<RefCell<Table>>) -> [Size; 2] {
    [
        Size::ZERO,
        Size::new(VIEWPORT.w, tbl.borrow().header_height()),
    ]
}

#[test]
fn hidden_body_root_offers_and_runs_no_scroll_action() {
    for idx in 0..2 {
        let mut fx = fixture();
        let tid = table_node(&fx.app.a11y_snapshot()).id;
        fx.app.resize(hidden_sizes(&fx.tbl)[idx], 1.0);
        assert!(!table_node(&fx.app.a11y_snapshot()).actions.scroll_to);
        for action in [A11yAction::ScrollTo, A11yAction::ScrollToRow(10)] {
            let via_app = fx.app.perform_a11y(tid, action.clone(), None).0;
            let direct = fx.tbl.borrow_mut().perform_a11y(tid, action, None);
            assert_eq!(
                (via_app, direct),
                (A11yResult::Unsupported, A11yResult::Unsupported)
            );
        }

        // Active and anchor stay on row 0, so Shift+Down selects rows 0 and 1.
        fx.app.resize(VIEWPORT, 1.0);
        focus_table_body(&mut fx.app);
        fx.app.handle(key_press(Key::Down, SHIFT_MODS));
        assert_eq!(fx.tbl.borrow().selected(), vec![0, 1]);
    }
}

#[test]
fn row_actions_on_a_hidden_body_do_nothing_before_the_next_publish() {
    for idx in 0..2 {
        let mut fx = fixture();
        let old_row = row_node_at(&fx.app.a11y_snapshot(), 3).id;
        fx.skip.set(true);
        fx.app.resize(hidden_sizes(&fx.tbl)[idx], 1.0);
        for action in ROW_ACTIONS {
            let result = fx.tbl.borrow_mut().perform_a11y(old_row, action, None);
            assert_eq!(result, A11yResult::Unsupported);
        }
        assert!(fx.tbl.borrow().selected().is_empty());
        assert!(fx.calls.borrow().is_empty());

        // The active row stays on row 0, so Enter activates row 0.
        fx.skip.set(false);
        fx.app.resize(VIEWPORT, 1.0);
        focus_table_body(&mut fx.app);
        fx.app.handle(key_press(Key::Enter, Mods::NONE));
        assert_eq!(*fx.calls.borrow(), vec![0]);
    }
}

const HEADER_ACTIONS: [A11yAction; 3] = [
    A11yAction::Press,
    A11yAction::Increment,
    A11yAction::Decrement,
];

#[test]
fn a_table_of_zero_size_offers_and_runs_no_header_action() {
    let mut fx = fixture();
    let header = header_nodes(&fx.app.a11y_snapshot())[0].id;
    let widths = fx.tbl.borrow().column_widths();
    fx.app.resize(Size::ZERO, 1.0);
    let snap = fx.app.a11y_snapshot();
    assert!(header_nodes(&snap)
        .iter()
        .all(|h| { !h.actions.press && !h.actions.increment && !h.actions.decrement }));
    for action in HEADER_ACTIONS {
        let via_app = fx.app.perform_a11y(header, action.clone(), None).0;
        let direct = fx.tbl.borrow_mut().perform_a11y(header, action, None);
        assert_eq!(
            (via_app, direct),
            (A11yResult::Unsupported, A11yResult::Unsupported)
        );
    }
    assert_eq!(fx.tbl.borrow().sort_state(), None);
    assert_eq!(fx.tbl.borrow().column_widths(), widths);

    // A header-only strip still shows its headers, so they still sort.
    fx.app.resize(hidden_sizes(&fx.tbl)[1], 1.0);
    let header = header_nodes(&fx.app.a11y_snapshot())[0].id;
    let result = fx.app.perform_a11y(header, A11yAction::Press, None).0;
    assert_eq!(result, A11yResult::Handled);
    assert!(fx.tbl.borrow().sort_state().is_some());
}
