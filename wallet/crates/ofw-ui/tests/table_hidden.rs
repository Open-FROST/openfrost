mod table_support;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, Point, Rect, Size, Theme, Widget,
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
    id: NodeId,
    table: Table,
    size: Size,
    skip: Rc<Cell<bool>>,
}

impl Widget for Unpublished {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.table.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        if !self.skip.get() {
            cx.paint_child(Rect::from_origin_size(Point::ZERO, self.size), &self.table);
        }
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if self.skip.get() {
            return Handled::No;
        }
        cx.dispatch_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            &mut self.table,
            ev,
        )
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        (!self.skip.get())
            .then(|| b.build_child(&self.table))
            .flatten()
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        if self.skip.get() {
            Vec::new()
        } else {
            vec![&self.table]
        }
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.skip.get() {
            Vec::new()
        } else {
            vec![&mut self.table]
        }
    }
}

struct Fixture {
    app: App,
    skip: Rc<Cell<bool>>,
    calls: Rc<RefCell<Vec<usize>>>,
}

impl Fixture {
    fn tbl(&self) -> &Table {
        &(self.app.root() as &dyn Any)
            .downcast_ref::<Unpublished>()
            .expect("root is Unpublished")
            .table
    }

    fn direct_perform(&mut self, id: NodeId, action: A11yAction) -> A11yResult {
        let mut out = A11yResult::Unsupported;
        let _ = self.app.update_root(|root, _| {
            let host = (root as &mut dyn Any)
                .downcast_mut::<Unpublished>()
                .expect("root is Unpublished");
            out = host.table.perform_a11y(id, action, None);
        });
        out
    }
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
    let skip = Rc::new(Cell::new(false));
    let root = Unpublished {
        id: NodeId::next(),
        table,
        size: Size::ZERO,
        skip: skip.clone(),
    };
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(VIEWPORT, 1.0);
    Fixture { app, skip, calls }
}

fn hidden_sizes(tbl: &Table) -> [Size; 2] {
    [Size::ZERO, Size::new(VIEWPORT.w, tbl.header_height())]
}

#[test]
fn hidden_body_root_offers_and_runs_no_scroll_action() {
    for idx in 0..2 {
        let mut fx = fixture();
        let tid = table_node(&fx.app.a11y_snapshot()).id;
        let size = hidden_sizes(fx.tbl())[idx];
        fx.app.resize(size, 1.0);
        assert!(!table_node(&fx.app.a11y_snapshot()).actions.scroll_to);
        for action in [A11yAction::ScrollTo, A11yAction::ScrollToRow(10)] {
            let via_app = fx.app.perform_a11y(tid, action.clone(), None).0;
            let direct = fx.direct_perform(tid, action);
            assert_eq!(
                (via_app, direct),
                (A11yResult::Unsupported, A11yResult::Unsupported)
            );
        }

        // Active and anchor stay on row 0, so Shift+Down selects rows 0 and 1.
        fx.app.resize(VIEWPORT, 1.0);
        focus_table_body(&mut fx.app);
        fx.app.handle(key_press(Key::Down, SHIFT_MODS));
        assert_eq!(fx.tbl().selected(), vec![0, 1]);
    }
}

#[test]
fn row_actions_on_a_hidden_body_do_nothing_before_the_next_publish() {
    for idx in 0..2 {
        let mut fx = fixture();
        let old_row = row_node_at(&fx.app.a11y_snapshot(), 3).id;
        let size = hidden_sizes(fx.tbl())[idx];
        fx.skip.set(true);
        fx.app.resize(size, 1.0);
        let _ = fx.app.update_root(|root, _| {
            let host = (root as &mut dyn Any)
                .downcast_mut::<Unpublished>()
                .expect("root is Unpublished");
            for action in ROW_ACTIONS {
                let result = host.table.perform_a11y(old_row, action, None);
                assert_eq!(result, A11yResult::Unsupported);
            }
        });
        assert!(fx.tbl().selected().is_empty());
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
    let widths = fx.tbl().column_widths();
    fx.app.resize(Size::ZERO, 1.0);
    let snap = fx.app.a11y_snapshot();
    assert!(header_nodes(&snap)
        .iter()
        .all(|h| !h.actions.press && !h.actions.increment && !h.actions.decrement));
    for action in HEADER_ACTIONS {
        let via_app = fx.app.perform_a11y(header, action.clone(), None).0;
        let direct = fx.direct_perform(header, action);
        assert_eq!(
            (via_app, direct),
            (A11yResult::Unsupported, A11yResult::Unsupported)
        );
    }
    assert_eq!(fx.tbl().sort_state(), None);
    assert_eq!(fx.tbl().column_widths(), widths);

    // A header-only strip still shows its headers, so they still sort.
    let strip = hidden_sizes(fx.tbl())[1];
    fx.app.resize(strip, 1.0);
    let header = header_nodes(&fx.app.a11y_snapshot())[0].id;
    let result = fx.app.perform_a11y(header, A11yAction::Press, None).0;
    assert_eq!(result, A11yResult::Handled);
    assert!(fx.tbl().sort_state().is_some());
}
