//! These tests verify that `App::republish` after a caught panic takes the default cursor as
//! current. The next effects then tell the host which cursor to show.

mod table_support;

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column, Cursor, Event, EventCx,
    Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Size, Theme, Widget,
};
use table_support::{move_pointer, sample_columns, SharedTable, TestModel};

/// `PanicOnBuild` panics in `build_a11y` while `armed` is set, the way a buggy widget would.
struct PanicOnBuild {
    id: NodeId,
    armed: Rc<Cell<bool>>,
}

impl Widget for PanicOnBuild {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(360.0, 40.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        assert!(!self.armed.get(), "sibling build panic");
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

/// `recovered_app` hovers a sortable header while the sibling's build panics, then catches the
/// panic and republishes. `App` took the header's cursor, but the host never got it.
fn recovered_app() -> App {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(5, calls, sorts);
    let tbl = Rc::new(RefCell::new(Table::new(sample_columns(), Box::new(model))));
    let armed = Rc::new(Cell::new(false));
    let sibling = PanicOnBuild {
        id: NodeId::next(),
        armed: armed.clone(),
    };
    let root = Column::new().push_flex(1.0, SharedTable(tbl)).push(sibling);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    armed.set(true);
    let hover = catch_unwind(AssertUnwindSafe(|| move_pointer(&mut app, 30.0, 12.0)));
    assert!(hover.is_err());
    armed.set(false);
    app.republish();
    app
}

#[test]
fn hover_after_recovery_sends_the_cursor_the_host_never_got() {
    let mut app = recovered_app();
    let fx = move_pointer(&mut app, 35.0, 12.0);
    assert!(fx.contains(&AppEffect::SetCursor(Cursor::Pointer)));
}

#[test]
fn next_event_after_recovery_resets_the_host_cursor() {
    let mut app = recovered_app();
    let key = Event::Key {
        key: Key::Char('q'),
        mods: Mods::NONE,
        down: true,
    };
    let fx = app.handle(key);
    assert!(fx.contains(&AppEffect::SetCursor(Cursor::Default)));
}
