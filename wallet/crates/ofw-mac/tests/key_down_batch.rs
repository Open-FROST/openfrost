//! These tests verify that one `keyDown:` is one focus-pinned batch across callbacks,
//! `sync_focus_state`, role transitions to `SecureTextField` and `finish_key_down`.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::effects::is_secure_focus;
use ofw_mac::secure::SecureInputState;
use ofw_mac::text_input::{
    drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_set_marked_text, sync_focus_state, ImeDriverHost, ImeState, TextInputHost,
    Utf16Range,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, TextInfo, Theme, Widget,
};

#[derive(Clone, Copy)]
enum Trigger {
    None,
    FocusOnReplace(NodeId),
    FocusOnCommit(NodeId),
    TurnSecureOnReplace,
}

#[derive(Clone)]
struct ProbeHandle {
    id: NodeId,
    role: Rc<RefCell<Role>>,
    text: Rc<RefCell<String>>,
    preedit: Rc<RefCell<String>>,
    events: Rc<RefCell<Vec<Event>>>,
}

struct KeyProbe {
    handle: ProbeHandle,
    trigger: Trigger,
}

impl KeyProbe {
    fn new(role: Role, initial: &str, trigger: Trigger) -> (KeyProbe, ProbeHandle) {
        let handle = ProbeHandle {
            id: NodeId::next(),
            role: Rc::new(RefCell::new(role)),
            text: Rc::new(RefCell::new(initial.into())),
            preedit: Rc::new(RefCell::new(String::new())),
            events: Rc::new(RefCell::new(Vec::new())),
        };
        (
            KeyProbe {
                handle: handle.clone(),
                trigger,
            },
            handle,
        )
    }

    fn apply_replace(&mut self, cx: &mut EventCx, range: (usize, usize), text: &str) {
        let cur = self.handle.text.borrow().clone();
        let pre: String = cur.chars().take(range.0).collect();
        let suf: String = cur.chars().skip(range.1).collect();
        *self.handle.text.borrow_mut() = format!("{pre}{text}{suf}");
        match self.trigger {
            Trigger::FocusOnReplace(next) => cx.request_focus(self, Some(next)),
            Trigger::TurnSecureOnReplace => *self.handle.role.borrow_mut() = Role::SecureTextField,
            _ => {}
        }
    }
}

impl Widget for KeyProbe {
    fn id(&self) -> NodeId {
        self.handle.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.handle.events.borrow_mut().push(ev.clone());
        match ev {
            Event::Text(s) => self.handle.text.borrow_mut().push_str(s),
            Event::ImePreedit { text, .. } => *self.handle.preedit.borrow_mut() = text.clone(),
            Event::ImeCommit(s) => {
                self.handle.preedit.borrow_mut().clear();
                self.handle.text.borrow_mut().push_str(s);
                if let Trigger::FocusOnCommit(next) = self.trigger {
                    cx.request_focus(self, Some(next));
                }
            }
            Event::ImeReplace { range, text } => self.apply_replace(cx, *range, text),
            _ => return Handled::No,
        }
        cx.request_redraw(self);
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let role = *self.handle.role.borrow();
        let mut node = A11yNode::new(self.handle.id, role, "F", b.bounds(Size::new(160.0, 32.0)));
        node.states = States::FOCUSABLE | States::EDITABLE;
        let text = self.handle.text.borrow().clone();
        node.text = Some(TextInfo {
            caret: text.chars().count(),
            value: text,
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

struct KeyHost {
    app: App,
    ime: ImeState,
    secure: SecureInputState,
    discards: usize,
}

impl KeyHost {
    fn new(a: KeyProbe, b: Option<KeyProbe>, focus: NodeId) -> KeyHost {
        let col = b.into_iter().fold(Column::new().push(a), Column::push);
        let mut app = App::new(Box::new(col), Theme::light());
        assert!(app.set_focus(Some(focus)).0);
        let mut secure = SecureInputState::new();
        secure.set_window_key(true);
        KeyHost {
            app,
            ime: ImeState::new(),
            secure,
            discards: 0,
        }
    }

    fn sync_step(&mut self, mut effects: Vec<ofw_ui::AppEffect>) {
        if sync_focus_state(&mut self.app, &mut self.ime, &mut self.secure, &mut effects) {
            self.discards += 1;
        }
    }
}

impl TextInputHost for KeyHost {
    fn snapshot(&self) -> ofw_ui::A11ySnapshot {
        self.app.a11y_snapshot()
    }
    fn focus(&self) -> Option<NodeId> {
        self.app.focus()
    }
    fn focus_changes(&self) -> u64 {
        self.app.focus_changes()
    }
    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        let (handled, fx) = self.app.handle_event_mut(ev);
        self.sync_step(fx);
        handled
    }
    fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> Handled {
        let (handled, fx) = self.app.deliver_to_mut(id, ev);
        self.sync_step(fx);
        handled
    }
    fn cancel_composition(&mut self, owner: NodeId) {
        let fx = self.app.cancel_composition(owner);
        self.sync_step(fx);
    }
    fn discard_input_context(&mut self) {
        self.discards += 1;
    }
}

impl ImeDriverHost for KeyHost {
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R {
        f(&mut self.ime)
    }
}

fn press(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn mark_step(host: &mut KeyHost, text: &str, caret: usize, rep: Utf16Range) {
    drive_ime_set_marked_text(host, text.into(), Utf16Range::new(caret, 0), rep);
}

#[test]
fn trigger_a_set_marked_text_moving_focus_never_leaks_key_on_finish_key_down() {
    for b_role in [Role::TextField, Role::SecureTextField] {
        let (b_widget, b) = KeyProbe::new(b_role, "", Trigger::None);
        let (a_widget, a) = KeyProbe::new(Role::TextField, "e", Trigger::FocusOnReplace(b.id));
        let mut host = KeyHost::new(a_widget, Some(b_widget), a.id);

        drive_ime_begin_key_down(&mut host);
        mark_step(&mut host, "é", 1, Utf16Range::new(0, 1));
        drive_ime_finish_key_down(&mut host, Some(press(Key::Char('e'))));
        assert_eq!(host.focus(), Some(b.id));
        assert!(a.preedit.borrow().is_empty() && b.events.borrow().is_empty());
    }
}

#[test]
fn trigger_b_second_callback_in_key_down_after_focus_move_drops_text_and_ime() {
    for b_role in [Role::TextField, Role::SecureTextField] {
        let (b_widget, b) = KeyProbe::new(b_role, "", Trigger::None);
        let (a_widget, a) = KeyProbe::new(Role::TextField, "", Trigger::FocusOnCommit(b.id));
        let mut host = KeyHost::new(a_widget, Some(b_widget), a.id);
        drive_ime_begin_key_down(&mut host);
        mark_step(&mut host, "ni", 2, Utf16Range::NOT_FOUND);
        drive_ime_finish_key_down(&mut host, Some(press(Key::Char('i'))));

        drive_ime_begin_key_down(&mut host);
        drive_ime_insert_text(&mut host, "你".into(), Utf16Range::NOT_FOUND);
        drive_ime_insert_text(&mut host, " ".into(), Utf16Range::NOT_FOUND);
        drive_ime_finish_key_down(&mut host, Some(press(Key::Space)));
        assert_eq!(host.focus(), Some(b.id));
        assert!(b.events.borrow().is_empty());
        assert_marked_then_insert_drops_for(b_role);
    }
}

fn assert_marked_then_insert_drops_for(b_role: Role) {
    let (b_w, b) = KeyProbe::new(b_role, "", Trigger::None);
    let (a_w, a) = KeyProbe::new(Role::TextField, "e", Trigger::FocusOnReplace(b.id));
    let mut host = KeyHost::new(a_w, Some(b_w), a.id);
    drive_ime_begin_key_down(&mut host);
    mark_step(&mut host, "é", 1, Utf16Range::new(0, 1));
    drive_ime_insert_text(&mut host, "é".into(), Utf16Range::NOT_FOUND);
    drive_ime_finish_key_down(&mut host, Some(press(Key::Char('e'))));
    assert!(b.events.borrow().is_empty());
}

#[test]
fn trigger_c_same_node_turning_secure_mid_batch_drops_trailing_preedit_and_key() {
    let (a_widget, a) = KeyProbe::new(Role::TextField, "e", Trigger::TurnSecureOnReplace);
    let mut host = KeyHost::new(a_widget, None, a.id);

    drive_ime_begin_key_down(&mut host);
    mark_step(&mut host, "é", 1, Utf16Range::new(0, 1));
    drive_ime_finish_key_down(&mut host, Some(press(Key::Char('e'))));

    assert!(is_secure_focus(&host.snapshot()) && host.secure.should_enable());
    assert!(!host.ime.has_marked_text() && a.preedit.borrow().is_empty());
    let seen = a.events.borrow();
    assert!(!seen
        .iter()
        .any(|ev| matches!(ev, Event::ImePreedit { text, .. } if !text.is_empty())));
    assert!(!seen.iter().any(|ev| matches!(ev, Event::Key { .. })));
}

#[test]
fn qwen_f2_insert_replacement_moving_focus_drops_second_insert_and_replacement() {
    for b_role in [Role::TextField, Role::SecureTextField] {
        for second_range in [Utf16Range::NOT_FOUND, Utf16Range::new(0, 1)] {
            let (b_widget, b) = KeyProbe::new(b_role, "z", Trigger::None);
            let (a_widget, a) = KeyProbe::new(Role::TextField, "e", Trigger::FocusOnReplace(b.id));
            let mut host = KeyHost::new(a_widget, Some(b_widget), a.id);

            drive_ime_begin_key_down(&mut host);
            drive_ime_insert_text(&mut host, "ab".into(), Utf16Range::new(0, 1));
            drive_ime_insert_text(&mut host, "c".into(), second_range);
            drive_ime_finish_key_down(&mut host, Some(press(Key::Char('c'))));
            assert_eq!((host.focus(), b.text.borrow().as_str()), (Some(b.id), "z"));
            assert!(b.events.borrow().is_empty());
        }
    }
}

#[test]
fn secure_focus_insert_text_and_aborted_plain_key_down_emit_nothing() {
    let (sec_widget, sec) = KeyProbe::new(Role::SecureTextField, "pw", Trigger::None);
    let sec_snap = KeyHost::new(sec_widget, None, sec.id).snapshot();
    let mut ime = ImeState::new();
    for rep in [Utf16Range::NOT_FOUND, Utf16Range::new(0, 1)] {
        assert!(ime.insert_text(&sec_snap, "x".into(), rep).is_empty());
    }

    let (b_widget, b) = KeyProbe::new(Role::TextField, "", Trigger::None);
    let (a_widget, a) = KeyProbe::new(Role::TextField, "", Trigger::None);
    let mut host = KeyHost::new(a_widget, Some(b_widget), a.id);
    drive_ime_begin_key_down(&mut host);
    drive_ime_insert_text(&mut host, "a".into(), Utf16Range::NOT_FOUND);
    assert!(host.app.set_focus(Some(b.id)).0);
    host.sync_step(Vec::new());
    drive_ime_finish_key_down(&mut host, Some(press(Key::Char('a'))));
    assert!(b.events.borrow().is_empty());
}
