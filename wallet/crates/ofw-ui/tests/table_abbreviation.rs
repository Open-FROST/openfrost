#![forbid(unsafe_code)]

use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
use ofw_ui::{A11yValue, App, Role, Size, Theme};

const FULL: &str = "tb1pexample0123456789abcdef";
const SHORT: &str = "tb1pex…cdef";

struct Identifier {
    full: &'static str,
    short: &'static str,
}

impl TableModel for Identifier {
    fn rows(&self) -> usize {
        1
    }
    fn row_key(&self, _: usize) -> u64 {
        1
    }
    fn revision(&self) -> u64 {
        0
    }
    fn cell(&self, _: usize, _: usize) -> String {
        self.full.to_owned()
    }
    fn display_cell(&self, _: usize, _: usize) -> String {
        self.short.to_owned()
    }
    fn sort(&mut self, _: usize, _: bool) {}
}

fn table(full: &'static str, short: &'static str) -> App {
    let column = Column {
        title: "Address".into(),
        width: 300.0,
        min_width: 100.0,
        align: Align::Left,
        sortable: false,
    };
    let table = Table::new(vec![column], Box::new(Identifier { full, short }));
    let mut app = App::new(Box::new(table), Theme::light());
    app.resize(Size::new(300.0, 100.0), 1.0);
    app
}

#[test]
fn abbreviations_change_only_paint_and_still_escape_controls() {
    let mut app = table(FULL, SHORT);
    let snap = app.a11y_snapshot();
    let cell = snap.nodes.iter().find(|n| n.role == Role::Cell).unwrap();
    assert_eq!(cell.value, Some(A11yValue::Text(FULL.into())));
    assert!(app.render().pixels() == table(SHORT, SHORT).render().pixels());
    assert!(app.render().pixels() != table(FULL, FULL).render().pixels());
    let mut control = table(FULL, "a\u{202e}b");
    assert!(control.render().pixels() == table("a◊b", "a◊b").render().pixels());
}
