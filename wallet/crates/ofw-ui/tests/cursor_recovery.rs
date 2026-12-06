//! These tests verify that `App::republish` after a caught panic takes the default cursor as
//! current. The next effects then tell the host which cursor to show, even when a widget sets the
//! default cursor itself.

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

/// `Hover` sets the cursor in `shape` on every pointer move it gets.
struct Hover {
    id: NodeId,
    shape: Rc<Cell<Cursor>>,
}

impl Widget for Hover {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(360.0, 40.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !matches!(ev, Event::MouseMove { .. }) {
            return Handled::No;
        }
        cx.set_cursor(self.shape.get());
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

/// `recovered_hover` shows the column resize cursor through a hover, then republishes the way
/// recovery from a caught panic does.
fn recovered_hover() -> (App, Rc<Cell<Cursor>>) {
    let shape = Rc::new(Cell::new(Cursor::ResizeCol));
    let hover = Hover {
        id: NodeId::next(),
        shape: shape.clone(),
    };
    let mut app = App::new(Box::new(hover), Theme::light());
    let fx = move_pointer(&mut app, 10.0, 10.0);
    assert!(fx.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));
    app.republish();
    (app, shape)
}

fn cursors(effects: &[AppEffect]) -> Vec<Cursor> {
    effects
        .iter()
        .filter_map(|fx| match fx {
            AppEffect::SetCursor(cursor) => Some(*cursor),
            _ => None,
        })
        .collect()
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

#[test]
fn widget_that_sets_the_default_cursor_after_recovery_still_resets_the_host() {
    let (mut app, shape) = recovered_hover();
    shape.set(Cursor::Default);
    let fx = move_pointer(&mut app, 12.0, 10.0);
    assert_eq!(cursors(&fx), vec![Cursor::Default]);
}

#[test]
fn widget_cursor_after_recovery_reaches_the_host_without_a_reset_after_it() {
    let (mut app, _) = recovered_hover();
    let fx = move_pointer(&mut app, 12.0, 10.0);
    assert_eq!(cursors(&fx), vec![Cursor::ResizeCol]);
}

#[test]
fn update_after_recovery_hands_the_host_one_reset() {
    let (mut app, _) = recovered_hover();
    assert_eq!(cursors(&app.update_root(|_, _| ())), vec![Cursor::Default]);
    let key = Event::Key {
        key: Key::Char('q'),
        mods: Mods::NONE,
        down: true,
    };
    assert!(cursors(&app.handle(key)).is_empty());
}
