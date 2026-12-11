//! These tests verify fresh-snapshot range conversion after buffered text and outward UTF-16
//! scalar boundary expansion.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::text_input::{
    drive_begin_key_down, drive_finish_key_down, drive_insert_text, drive_set_marked_text,
    first_rect_from_snapshot, slice_utf16_range, substring_from_snapshot, ImeState, Utf16Range,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Rect, Role, Size, States, TextInfo, Theme, Widget,
};

struct DocBox {
    id: NodeId,
    text: Rc<RefCell<String>>,
    preedit: Rc<RefCell<String>>,
    bounds: Vec<Rect>,
}

impl DocBox {
    fn new(
        initial: &str,
        bounds: Vec<Rect>,
    ) -> (DocBox, NodeId, Rc<RefCell<String>>, Rc<RefCell<String>>) {
        let id = NodeId::next();
        let text = Rc::new(RefCell::new(initial.into()));
        let preedit = Rc::new(RefCell::new(String::new()));
        let widget = DocBox {
            id,
            text: text.clone(),
            preedit: preedit.clone(),
            bounds,
        };
        (widget, id, text, preedit)
    }
}

impl Widget for DocBox {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(200.0, 36.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Text(s) | Event::ImeCommit(s) => {
                self.preedit.borrow_mut().clear();
                self.text.borrow_mut().push_str(s);
            }
            Event::ImePreedit { text, .. } => *self.preedit.borrow_mut() = text.clone(),
            Event::ImeReplace { range, text } => {
                let cur = self.text.borrow().clone();
                let pre: String = cur.chars().take(range.0).collect();
                let suf: String = cur.chars().skip(range.1).collect();
                self.preedit.borrow_mut().clear();
                *self.text.borrow_mut() = format!("{pre}{text}{suf}");
            }
            _ => return Handled::No,
        }
        cx.request_redraw(self);
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "Doc",
            b.bounds(Size::new(200.0, 36.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        let value = format!("{}{}", self.text.borrow(), self.preedit.borrow());
        let len = value.chars().count();
        let char_bounds = if self.bounds.len() == len {
            self.bounds.clone()
        } else {
            Vec::new()
        };
        node.text = Some(TextInfo {
            value,
            selection: (len, len),
            caret: len,
            marked_range: None,
            attributes: Vec::new(),
            char_bounds,
        });
        Some(b.add_leaf(node))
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

#[test]
fn buffered_insert_flushes_before_converting_replacement_range_in_same_key_down() {
    let (doc, id, text, _) = DocBox::new("", Vec::new());
    let mut app = App::new(Box::new(Column::new().push(doc)), Theme::light());
    assert!(app.set_focus(Some(id)).0);

    let mut ime = ImeState::new();
    drive_begin_key_down(&mut app, &mut ime);
    drive_insert_text(&mut app, &mut ime, "a".into(), Utf16Range::NOT_FOUND);
    drive_insert_text(&mut app, &mut ime, "b".into(), Utf16Range::new(0, 1));
    let key_b = Event::Key {
        key: Key::Char('b'),
        mods: Mods::NONE,
        down: true,
    };
    drive_finish_key_down(&mut app, &mut ime, Some(key_b));
    assert_eq!(*text.borrow(), "b");
}

#[test]
fn buffered_insert_flushes_before_set_marked_text_replacement_range() {
    let (doc, id, text, preedit) = DocBox::new("", Vec::new());
    let mut app = App::new(Box::new(Column::new().push(doc)), Theme::light());
    assert!(app.set_focus(Some(id)).0);

    let mut ime = ImeState::new();
    drive_begin_key_down(&mut app, &mut ime);
    drive_insert_text(&mut app, &mut ime, "e".into(), Utf16Range::NOT_FOUND);
    drive_set_marked_text(
        &mut app,
        &mut ime,
        "é".into(),
        Utf16Range::new(1, 0),
        Utf16Range::new(0, 1),
    );
    assert_eq!(*text.borrow(), "");
    assert_eq!(*preedit.borrow(), "é");
}

#[test]
fn nonempty_utf16_range_expands_outward_across_emoji() {
    let bounds = vec![
        Rect::new(10.0, 20.0, 8.0, 16.0),
        Rect::new(18.0, 20.0, 14.0, 16.0),
        Rect::new(32.0, 20.0, 8.0, 16.0),
    ];
    let (doc, id, text, _) = DocBox::new("a😀b", bounds);
    let mut app = App::new(Box::new(Column::new().push(doc)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let snap = app.a11y_snapshot();

    let (half, full) = (Utf16Range::new(1, 1), Utf16Range::new(1, 2));
    assert_eq!(
        substring_from_snapshot(&snap, half),
        Some(("😀".into(), full))
    );
    assert_eq!(
        first_rect_from_snapshot(&snap, half),
        (Rect::new(18.0, 20.0, 14.0, 16.0), full)
    );
    let mut ime = ImeState::new();
    drive_insert_text(&mut app, &mut ime, "x".into(), half);
    assert_eq!(*text.borrow(), "axb");
}

#[test]
fn empty_utf16_range_stays_empty_even_inside_surrogate_pair() {
    let bounds = vec![
        Rect::new(10.0, 20.0, 8.0, 16.0),
        Rect::new(18.0, 20.0, 14.0, 16.0),
        Rect::new(32.0, 20.0, 8.0, 16.0),
    ];
    let (doc, id, _, _) = DocBox::new("a😀b", bounds);
    let mut app = App::new(Box::new(Column::new().push(doc)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let snap = app.a11y_snapshot();

    assert_eq!(
        slice_utf16_range("a😀b", Utf16Range::new(2, 0)),
        Some(("".into(), Utf16Range::new(1, 0)))
    );
    assert_eq!(
        first_rect_from_snapshot(&snap, Utf16Range::new(2, 0)),
        (Rect::new(18.0, 20.0, 0.0, 16.0), Utf16Range::new(1, 0))
    );
}
