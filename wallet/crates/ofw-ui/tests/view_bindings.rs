#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, RailItem, Role, Row, SideRail, Size, Theme, Widget,
};

const VIEW: Size = Size::new(240.0, 140.0);

fn rail(badge: bool) -> App {
    let mut rail = SideRail::new(vec![RailItem::new("Activity"), RailItem::new("Coins")]);
    if badge {
        rail = rail.with_badge(1, "Needs a label\u{202e}");
    }
    let mut app = App::new(Box::new(rail), Theme::light());
    app.resize(VIEW, 1.0);
    app
}

#[test]
fn badge_changes_paint_and_adds_escaped_context_to_just_one_button() {
    let mut marked = rail(true);
    let snap = marked.a11y_snapshot();
    snap.validate().unwrap();
    let names: Vec<_> = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::Button)
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(names, ["Activity", "Coins, Needs a label[U+202E RLO]"]);
    assert!(marked.render().pixels() != rail(false).render().pixels());
}

struct Values(&'static str);

impl TableModel for Values {
    fn rows(&self) -> usize {
        2
    }
    fn revision(&self) -> u64 {
        0
    }
    fn row_key(&self, row: usize) -> u64 {
        row as u64
    }
    fn cell(&self, row: usize, _: usize) -> String {
        if row == 0 {
            self.0.into()
        } else {
            "Waiting".into()
        }
    }
    fn cell_integer(&self, row: usize, _: usize) -> Option<i64> {
        (row == 0).then_some(-1)
    }
    fn cell_warning(&self, row: usize, _: usize) -> Option<&str> {
        (row == 1).then_some("Payment\u{202e} pending")
    }
    fn sort(&mut self, _: usize, _: bool) {}
}

fn table() -> Table {
    with_amount("-0.00000001 BTC")
}

fn with_amount(text: &'static str) -> Table {
    let column = Column {
        title: "Amount".into(),
        width: VIEW.w,
        min_width: 32.0,
        align: Align::Right,
        sortable: false,
    };
    Table::new(vec![column], Box::new(Values(text)))
}

#[test]
fn optional_integer_keeps_the_display_text_and_plain_cells_stay_text() {
    let mut app = App::new(Box::new(table()), Theme::light());
    app.resize(VIEW, 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    let values: Vec<_> = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::Cell)
        .filter_map(|n| n.value.clone())
        .collect();
    assert_eq!(
        values,
        [
            A11yValue::int(-1, "-0.00000001 BTC"),
            A11yValue::Text("Waiting".into())
        ]
    );
}

struct Probe(NodeId, Rc<Cell<bool>>);

impl Widget for Probe {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        self.1.set(true);
        Size::ZERO
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, _: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![]
    }
}

#[test]
fn table_can_refresh_dependent_controls_after_keyboard_selection() {
    for enabled in [false, true] {
        let flag = Rc::new(Cell::new(false));
        let table = table().relayout_on_input(enabled);
        let id = table.id();
        let root = Row::new()
            .push(Probe(NodeId::next(), flag.clone()))
            .push_flex(1.0, table);
        let mut app = App::new(Box::new(root), Theme::light());
        app.resize(VIEW, 1.0);
        let _ = app.set_focus(Some(id));
        flag.set(false);
        app.handle(Event::Key {
            key: Key::Down,
            down: true,
            mods: Mods::NONE,
        });
        assert_eq!(flag.get(), enabled);
    }
}
#[test]
fn narrow_integer_cells_never_leave_a_misleading_prefix() {
    let pixels = |amount| {
        let mut app = App::new(Box::new(with_amount(amount)), Theme::light());
        app.resize(Size::new(72.0, VIEW.h), 1.0);
        app.render().pixels().to_vec()
    };
    assert!(pixels("-0.00000001 BTC") == pixels("-1.23456789 BTC"));
    assert!(pixels("-1") != pixels("-1.23456789 BTC"));
}

#[test]
fn warnings_keep_their_explanation_and_amber_text_when_selected() {
    const AMBER: u32 = 0xFF8A5200;
    const SPOKEN: &str = "Payment[U+202E RLO] pending";
    let mut app = App::new(Box::new(table()), Theme::light());
    app.resize(VIEW, 2.0);
    let snap = app.a11y_snapshot();
    let cells: Vec<_> = snap.nodes.iter().filter(|n| n.role == Role::Cell).collect();
    assert!(cells[0].description.is_none());
    assert_eq!(cells[1].description.as_deref(), Some(SPOKEN));
    assert!(app.render().pixels().contains(&AMBER));
    let row = cells[1].parent.unwrap();
    assert_eq!(
        app.perform_a11y(row, A11yAction::Select, None).0,
        A11yResult::Handled
    );
    assert!(app.render().pixels().contains(&AMBER));
    app.a11y_snapshot().validate().unwrap();
}
