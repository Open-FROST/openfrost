//! These tests verify that the end of a composition lays the tree out again, whatever ended it and
//! whether or not the text changed. A form rebuilds its hints and drafts from its fields in layout,
//! so a mark that ends without one leaves the form with a state the field no longer has.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, Point, Rect, Size, TextField, Theme, Widget,
};
use std::cell::Cell;
use std::rc::Rc;

/// A form of one field that counts its layouts.
struct Form {
    id: NodeId,
    field: TextField,
    size: Size,
    layouts: Rc<Cell<usize>>,
}

impl Widget for Form {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.layouts.set(self.layouts.get() + 1);
        self.size = self.field.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.field.paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let rect = Rect::from_origin_size(Point::ZERO, self.size);
        cx.dispatch_child(rect, &mut self.field, ev)
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        builder.build_child(&self.field)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.field]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.field]
    }
}

/// `layouts_after` marks text in a field that holds "30", sends `end` and counts its layouts.
fn layouts_after(end: Event) -> usize {
    let field = TextField::new().with_value("30");
    let (focus, layouts) = (field.id(), Rc::new(Cell::new(0)));
    let form = Form {
        id: NodeId::next(),
        field,
        size: Size::ZERO,
        layouts: layouts.clone(),
    };
    let mut app = App::new(Box::new(form), Theme::light());
    assert!(app.set_focus(Some(focus)).0);
    app.handle(Event::ImePreedit {
        text: "0".into(),
        caret: 1,
    });
    let before = layouts.get();
    app.handle(end);
    layouts.get() - before
}

#[test]
fn a_cancelled_mark_lays_out_again() {
    let text = String::new();
    assert_eq!(layouts_after(Event::ImePreedit { text, caret: 0 }), 1);
}

#[test]
fn a_mark_that_ends_with_the_window_focus_lays_out_again() {
    assert_eq!(layouts_after(Event::FocusWindow(false)), 1);
}

#[test]
fn a_mark_that_tab_cancels_lays_out_again() {
    let (key, mods) = (Key::Tab, Mods::default());
    let tab = Event::Key {
        key,
        mods,
        down: true,
    };
    assert!(layouts_after(tab) >= 1);
}

#[test]
fn typing_over_a_mark_lays_out_again() {
    assert_eq!(layouts_after(Event::Text("0".into())), 1);
}

#[test]
fn an_accepted_mark_lays_out_again() {
    assert_eq!(layouts_after(Event::ImeCommit("0".into())), 1);
    assert_eq!(layouts_after(Event::ImeUnmark), 1);
}
