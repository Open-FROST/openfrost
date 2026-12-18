//! These tests verify that one callback's event batch stays on its initial node and that a
//! handled `Key` suppresses its trailing `Text`.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::secure::{plan_key_down, KeyDownPlan};
use ofw_mac::text_input::{
    drive_batch, drive_begin_key_down, drive_finish_key_down, drive_insert_text,
    drive_set_marked_text, ImeState, Utf16Range,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, TextInfo, Theme, Widget,
};

#[derive(Clone, Copy)]
enum Action {
    None,
    HandleKeyA,
    FocusOnKey(NodeId, Handled),
    FocusOnReplace(NodeId),
    FocusOnText(NodeId),
}

struct BatchField {
    id: NodeId,
    role: Role,
    action: Action,
    events: Rc<RefCell<Vec<Event>>>,
    text: String,
    preedit: String,
}

impl BatchField {
    fn new(id: NodeId, role: Role, action: Action) -> (BatchField, Rc<RefCell<Vec<Event>>>) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let field = BatchField {
            id,
            role,
            action,
            events: events.clone(),
            text: "e".into(),
            preedit: String::new(),
        };
        (field, events)
    }

    fn apply_edit(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Text(s) | Event::ImeCommit(s) => {
                self.text.push_str(s);
                if let Action::FocusOnText(next) = self.action {
                    cx.request_focus(self, Some(next));
                }
            }
            Event::ImePreedit { text, .. } => self.preedit = text.clone(),
            Event::ImeReplace { range, text } => {
                let pre: String = self.text.chars().take(range.0).collect();
                let suf: String = self.text.chars().skip(range.1).collect();
                self.text = format!("{pre}{text}{suf}");
                if let Action::FocusOnReplace(next) = self.action {
                    cx.request_focus(self, Some(next));
                }
            }
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl Widget for BatchField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.events.borrow_mut().push(ev.clone());
        if let Event::Key {
            key: Key::Char('a'),
            down: true,
            ..
        } = ev
        {
            match self.action {
                Action::HandleKeyA => return Handled::Yes,
                Action::FocusOnKey(next, handled) => {
                    cx.request_focus(self, Some(next));
                    return handled;
                }
                _ => return Handled::No,
            }
        }
        self.apply_edit(cx, ev)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Field",
            b.bounds(Size::new(160.0, 32.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.text = Some(TextInfo {
            value: self.text.clone(),
            caret: self.text.chars().count(),
            ..TextInfo::default()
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

fn key_a() -> Event {
    Event::Key {
        key: Key::Char('a'),
        mods: Mods::NONE,
        down: true,
    }
}

#[test]
fn secure_key_moving_focus_never_delivers_trailing_text_to_plain_field() {
    for handled in [Handled::Yes, Handled::No] {
        let (sec_id, plain_id) = (NodeId::next(), NodeId::next());
        let (sec, _) = BatchField::new(
            sec_id,
            Role::SecureTextField,
            Action::FocusOnKey(plain_id, handled),
        );
        let (plain, plain_events) = BatchField::new(plain_id, Role::TextField, Action::None);
        let mut app = App::new(
            Box::new(Column::new().push(sec).push(plain)),
            Theme::light(),
        );
        assert!(app.set_focus(Some(sec_id)).0);

        let KeyDownPlan::Direct(batch) =
            plan_key_down(&app.a11y_snapshot(), Some(key_a()), Some("a"))
        else {
            panic!("expected direct plan on secure focus");
        };
        drive_batch(&mut app, batch);
        assert_eq!(app.focus(), Some(plain_id));
        assert!(plain_events.borrow().is_empty());
    }
}

#[test]
fn handling_key_char_a_suppresses_text_a() {
    for role in [Role::TextField, Role::SecureTextField] {
        let id = NodeId::next();
        let (field, seen) = BatchField::new(id, role, Action::HandleKeyA);
        let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
        assert!(app.set_focus(Some(id)).0);

        if role == Role::SecureTextField {
            let KeyDownPlan::Direct(batch) =
                plan_key_down(&app.a11y_snapshot(), Some(key_a()), Some("a"))
            else {
                panic!("expected direct plan");
            };
            drive_batch(&mut app, batch);
        } else {
            let mut ime = ImeState::new();
            drive_begin_key_down(&mut app, &mut ime);
            drive_insert_text(&mut app, &mut ime, "a".into(), Utf16Range::NOT_FOUND);
            drive_finish_key_down(&mut app, &mut ime, Some(key_a()));
        }
        assert_eq!(*seen.borrow(), vec![key_a()]);
    }
}

#[test]
fn ime_replace_moving_focus_drops_trailing_preedit() {
    let (id_a, id_b) = (NodeId::next(), NodeId::next());
    let (field_a, seen_a) = BatchField::new(id_a, Role::TextField, Action::FocusOnReplace(id_b));
    let (field_b, seen_b) = BatchField::new(id_b, Role::TextField, Action::None);
    let mut app = App::new(
        Box::new(Column::new().push(field_a).push(field_b)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(id_a)).0);

    let mut ime = ImeState::new();
    drive_set_marked_text(
        &mut app,
        &mut ime,
        "é".into(),
        Utf16Range::new(1, 0),
        Utf16Range::new(0, 1),
    );
    assert_eq!(app.focus(), Some(id_b));
    assert!(matches!(seen_a.borrow()[0], Event::ImeReplace { .. }));
    assert!(seen_b.borrow().is_empty());
    assert!(!ime.has_marked_text(), "the left composition ends");
    let cancel = Event::ImePreedit {
        text: String::new(),
        caret: 0,
    };
    assert_eq!(seen_a.borrow()[1..], [cancel]);
    drive_insert_text(&mut app, &mut ime, "x".into(), Utf16Range::NOT_FOUND);
    assert_eq!(*seen_b.borrow(), vec![Event::Text("x".into())]);
}

#[test]
fn flushed_pending_text_moving_focus_drops_trailing_replacement() {
    let (id_a, id_b) = (NodeId::next(), NodeId::next());
    let (field_a, _) = BatchField::new(id_a, Role::TextField, Action::FocusOnText(id_b));
    let (field_b, seen_b) = BatchField::new(id_b, Role::TextField, Action::None);
    let mut app = App::new(
        Box::new(Column::new().push(field_a).push(field_b)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(id_a)).0);

    let mut ime = ImeState::new();
    drive_begin_key_down(&mut app, &mut ime);
    drive_insert_text(&mut app, &mut ime, "x".into(), Utf16Range::NOT_FOUND);
    drive_insert_text(&mut app, &mut ime, "y".into(), Utf16Range::new(0, 1));
    assert_eq!(app.focus(), Some(id_b));
    assert!(seen_b.borrow().is_empty());
}
