//! These tests verify composition ownership, cancellation, role changes, Edit commits and ranges.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::menu::{edit_shortcut_command, CMD_COPY, CMD_CUT, CMD_PASTE, CMD_SELECT_ALL};
use ofw_mac::text_input::{
    drive_begin_key_down, drive_discard_composition, drive_finish_key_down, drive_insert_text,
    drive_menu_bar_command, drive_set_marked_text, drive_sync_focus, marked_range_from_snapshot,
    ImeState, Utf16Range,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, TextInfo, Theme, Widget,
};

struct PreeditBox {
    id: NodeId,
    role: Rc<RefCell<Role>>,
    publish_marked: bool,
    text: Rc<RefCell<String>>,
    preedit: Rc<RefCell<String>>,
    seen_keys: Rc<RefCell<Vec<Key>>>,
}

#[derive(Clone)]
struct BoxState {
    id: NodeId,
    role: Rc<RefCell<Role>>,
    text: Rc<RefCell<String>>,
    preedit: Rc<RefCell<String>>,
    seen_keys: Rc<RefCell<Vec<Key>>>,
}

impl BoxState {
    fn new(role: Role, publish_marked: bool) -> (PreeditBox, BoxState) {
        let state = BoxState {
            id: NodeId::next(),
            role: Rc::new(RefCell::new(role)),
            text: Rc::new(RefCell::new(String::new())),
            preedit: Rc::new(RefCell::new(String::new())),
            seen_keys: Rc::new(RefCell::new(Vec::new())),
        };
        let widget = PreeditBox {
            id: state.id,
            role: state.role.clone(),
            publish_marked,
            text: state.text.clone(),
            preedit: state.preedit.clone(),
            seen_keys: state.seen_keys.clone(),
        };
        (widget, state)
    }

    fn displayed(&self) -> String {
        format!("{}{}", self.text.borrow(), self.preedit.borrow())
    }
}

impl Widget for PreeditBox {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(180.0, 36.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Text(s) | Event::Paste(s) => self.text.borrow_mut().push_str(s),
            Event::ImePreedit { text, .. } => *self.preedit.borrow_mut() = text.clone(),
            Event::ImeUnmark => {
                self.text.borrow_mut().push_str(&self.preedit.take());
            }
            Event::ImeCommit(s) => {
                self.preedit.borrow_mut().clear();
                self.text.borrow_mut().push_str(s);
            }
            Event::Key {
                key,
                mods,
                down: true,
            } if mods.cmd => self.seen_keys.borrow_mut().push(*key),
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
            *self.role.borrow(),
            "Input",
            b.bounds(Size::new(180.0, 36.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        let base_len = self.text.borrow().chars().count();
        let value = format!("{}{}", self.text.borrow(), self.preedit.borrow());
        let len = value.chars().count();
        let marked_range =
            (self.publish_marked && !self.preedit.borrow().is_empty()).then_some((base_len, len));
        node.text = Some(TextInfo {
            value,
            selection: (len, len),
            caret: base_len,
            marked_range,
            attributes: Vec::new(),
            char_bounds: Vec::new(),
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

fn mark(app: &mut App, ime: &mut ImeState, text: &str) {
    let caret = text.chars().map(char::len_utf16).sum();
    drive_set_marked_text(
        app,
        ime,
        text.into(),
        Utf16Range::new(caret, 0),
        Utf16Range::NOT_FOUND,
    );
}

#[test]
fn stale_composition_after_focus_move_cancels_owner_and_emits_nothing_to_new_focus() {
    let (box_a, state_a) = BoxState::new(Role::TextField, true);
    let (box_b, state_b) = BoxState::new(Role::TextField, true);
    let mut app = App::new(
        Box::new(Column::new().push(box_a).push(box_b)),
        Theme::light(),
    );
    let mut ime = ImeState::new();

    assert!(app.set_focus(Some(state_a.id)).0);
    mark(&mut app, &mut ime, "ni");
    assert_eq!(state_a.displayed(), "ni");
    assert!(app.set_focus(Some(state_b.id)).0);
    drive_insert_text(&mut app, &mut ime, "你".into(), Utf16Range::NOT_FOUND);
    assert_eq!(
        (state_a.displayed(), state_b.displayed()),
        ("".into(), "".into())
    );

    assert!(app.set_focus(Some(state_a.id)).0);
    mark(&mut app, &mut ime, "ni");
    assert!(app.set_focus(Some(state_b.id)).0);
    mark(&mut app, &mut ime, "hao");
    assert_eq!(
        (state_a.displayed(), state_b.displayed()),
        ("".into(), "".into())
    );
}

fn published_marked(app: &App, id: NodeId) -> Option<(usize, usize)> {
    app.a11y_snapshot()
        .node(id)
        .and_then(|n| n.text.as_ref())
        .and_then(|t| t.marked_range)
}

#[test]
fn preedit_ni_then_resign_key_then_x_leaves_only_x() {
    let (box_a, state_a) = BoxState::new(Role::TextField, true);
    let mut app = App::new(Box::new(Column::new().push(box_a)), Theme::light());
    assert!(app.set_focus(Some(state_a.id)).0);

    let mut ime = ImeState::new();
    mark(&mut app, &mut ime, "ni");
    drive_discard_composition(&mut app, &mut ime);
    let _ = app.handle(Event::FocusWindow(false));
    assert_eq!(state_a.displayed(), "");
    assert_eq!(published_marked(&app, state_a.id), None);

    let _ = app.handle(Event::FocusWindow(true));
    drive_begin_key_down(&mut app, &mut ime);
    drive_insert_text(&mut app, &mut ime, "x".into(), Utf16Range::NOT_FOUND);
    let key_x = Event::Key {
        key: Key::Char('x'),
        mods: Mods::NONE,
        down: true,
    };
    drive_finish_key_down(&mut app, &mut ime, Some(key_x));
    assert_eq!(state_a.displayed(), "x");
}

#[test]
fn role_changing_to_secure_clears_and_cancels_composition_on_same_node() {
    let (box_a, state_a) = BoxState::new(Role::TextField, true);
    let mut app = App::new(Box::new(Column::new().push(box_a)), Theme::light());
    assert!(app.set_focus(Some(state_a.id)).0);

    let mut ime = ImeState::new();
    mark(&mut app, &mut ime, "ni");
    *state_a.role.borrow_mut() = Role::SecureTextField;
    let _ = app.update_root(|_, _| ());
    assert!(drive_sync_focus(&mut app, &mut ime));
    assert!(!ime.has_marked_text());
    assert_eq!(state_a.displayed(), "");
}

#[test]
fn edit_menu_commands_and_cmd_v_commit_marked_text_before_dispatching() {
    let cmd_v = Event::Key {
        key: Key::Char('v'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    };
    assert_eq!(edit_shortcut_command(Some(&cmd_v)), Some(CMD_PASTE));

    let (box_a, state_a) = BoxState::new(Role::TextField, true);
    let mut app = App::new(Box::new(Column::new().push(box_a)), Theme::light());
    assert!(app.set_focus(Some(state_a.id)).0);
    let mut ime = ImeState::new();
    mark(&mut app, &mut ime, "ni");
    drive_menu_bar_command(&mut app, &mut ime, CMD_PASTE, Some("bc1q".into()));
    assert!(!ime.has_marked_text() && state_a.displayed() == "nibc1q");

    for (cmd, key) in [(CMD_COPY, 'c'), (CMD_CUT, 'x'), (CMD_SELECT_ALL, 'a')] {
        state_a.seen_keys.borrow_mut().clear();
        mark(&mut app, &mut ime, "!");
        drive_menu_bar_command(&mut app, &mut ime, cmd, None);
        assert!(!ime.has_marked_text() && *state_a.seen_keys.borrow() == vec![Key::Char(key)]);
    }
}

#[test]
fn marked_range_agrees_with_has_marked_text_when_widget_omits_marked_range() {
    let (box_a, state_a) = BoxState::new(Role::TextField, false);
    let mut app = App::new(Box::new(Column::new().push(box_a)), Theme::light());
    assert!(app.set_focus(Some(state_a.id)).0);
    let _ = app.handle(Event::Text("a😀".into()));

    let mut ime = ImeState::new();
    mark(&mut app, &mut ime, "你😀");
    assert!(ime.has_marked_text());
    assert_eq!(
        marked_range_from_snapshot(&app.a11y_snapshot(), &ime),
        Utf16Range::new(3, 3)
    );
}

#[test]
fn marked_range_falls_back_to_caret_when_published_marked_range_is_empty() {
    let id = NodeId::next();
    let mut base = App::new(Box::new(Column::new()), Theme::light()).a11y_snapshot();
    let mut ime = ImeState::new();
    let _ = ime.set_marked_text(
        &base,
        "你😀".into(),
        Utf16Range::new(3, 0),
        Utf16Range::NOT_FOUND,
    );
    for empty_range in [Some((2, 2)), Some((9, 9))] {
        let mut node = A11yNode::new(id, Role::TextField, "Input", ofw_ui::Rect::ZERO);
        node.text = Some(TextInfo {
            value: "a😀".into(),
            caret: 2,
            marked_range: empty_range,
            ..TextInfo::default()
        });
        base.focus = Some(id);
        base.nodes = vec![node];
        assert!(ime.has_marked_text());
        assert_eq!(
            marked_range_from_snapshot(&base, &ime),
            Utf16Range::new(3, 3)
        );
    }
}
