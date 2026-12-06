//! These tests verify Carbon secure-input balancing, secure key routing and `ImeState` redaction.

use ofw_mac::secure::{plan_key_down, KeyDownPlan, SecureInputState, SecureInputTransition};
use ofw_mac::text_input::{ImeState, Utf16Range};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

const SECRET: &str = "hunter2";
const PENDING: &str = "rpcpass9";

struct RoleField {
    id: NodeId,
    role: Role,
}

impl Widget for RoleField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(140.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Field",
            b.bounds(Size::new(140.0, 32.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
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

fn focused_snapshot(role: Role) -> A11ySnapshot {
    let id = NodeId::next();
    let mut app = App::new(
        Box::new(Column::new().push(RoleField { id, role })),
        Theme::light(),
    );
    assert!(app.set_focus(Some(id)).0);
    app.a11y_snapshot()
}

fn apply_counted(count: &mut i32, step: SecureInputTransition) {
    match step {
        SecureInputTransition::None => {}
        SecureInputTransition::Enable => *count += 1,
        SecureInputTransition::Disable => *count -= 1,
    }
    assert!(
        (0..=1).contains(count),
        "OS secure-input count went out of bounds: {count}"
    );
}

#[test]
fn state_machine_never_enables_twice_or_disables_without_enabling() {
    let mut s = SecureInputState::new();
    let mut count = 0i32;
    apply_counted(&mut count, s.set_secure_focus(false));
    apply_counted(&mut count, s.set_window_key(false));
    assert_eq!(count, 0);

    apply_counted(&mut count, s.set_secure_focus(true));
    assert_eq!(count, 0);
    apply_counted(&mut count, s.set_window_key(true));
    assert_eq!(count, 1);
    apply_counted(&mut count, s.set_window_key(true));
    apply_counted(&mut count, s.set_secure_focus(true));
    assert_eq!(count, 1);

    apply_counted(&mut count, s.set_secure_focus(false));
    assert_eq!(count, 0);
    apply_counted(&mut count, s.set_secure_focus(false));
    assert_eq!(count, 0);
}

#[test]
fn state_machine_disables_on_resign_deactivate_and_close() {
    let mut s = SecureInputState::new();
    let mut count = 0i32;
    apply_counted(&mut count, s.set_secure_focus(true));
    apply_counted(&mut count, s.set_window_key(true));
    assert_eq!(count, 1);

    apply_counted(&mut count, s.set_app_active(false));
    assert_eq!(count, 0);
    apply_counted(&mut count, s.set_window_key(false));
    assert_eq!(count, 0);

    apply_counted(&mut count, s.set_window_key(true));
    assert_eq!(count, 0);
    apply_counted(&mut count, s.set_app_active(true));
    assert_eq!(count, 1);

    apply_counted(&mut count, s.close_window());
    assert_eq!(count, 0);
    apply_counted(&mut count, s.close_window());
    apply_counted(&mut count, s.set_secure_focus(true));
    apply_counted(&mut count, s.set_window_key(true));
    assert_eq!(count, 0);
}

#[test]
fn secure_focus_makes_key_path_skip_ime() {
    let plain = focused_snapshot(Role::TextField);
    let sec = focused_snapshot(Role::SecureTextField);
    let key_s = Event::Key {
        key: Key::Char('s'),
        mods: Mods::NONE,
        down: true,
    };
    assert_eq!(
        plan_key_down(&plain, Some(key_s.clone()), Some("s")),
        KeyDownPlan::Ime
    );
    assert_eq!(
        plan_key_down(&sec, Some(key_s.clone()), Some("s")),
        KeyDownPlan::Direct(vec![key_s, Event::Text("s".into())])
    );

    let enter = Event::Key {
        key: Key::Enter,
        mods: Mods::NONE,
        down: true,
    };
    assert_eq!(
        plan_key_down(&sec, Some(enter.clone()), Some("\r")),
        KeyDownPlan::Direct(vec![enter])
    );
}

#[test]
fn secure_focus_suppresses_text_on_command_shortcuts() {
    let sec = focused_snapshot(Role::SecureTextField);
    let cmd_c = Event::Key {
        key: Key::Char('c'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    };
    assert_eq!(
        plan_key_down(&sec, Some(cmd_c.clone()), Some("c")),
        KeyDownPlan::Direct(vec![cmd_c])
    );
}

#[test]
fn ime_state_debug_redacts_marked_and_pending_text() {
    let mut ime = ImeState::new();
    let _ = ime.set_marked_text(SECRET.into(), Utf16Range::new(7, 0));
    let dbg_marked = format!("{ime:?}");
    let pretty_marked = format!("{ime:#?}");
    assert!(!dbg_marked.contains(SECRET));
    assert!(!pretty_marked.contains(SECRET));
    assert!(dbg_marked.contains(".."));

    ime.begin_key_down();
    let _ = ime.insert_text(PENDING.into());
    let dbg_pending = format!("{ime:?}");
    assert!(!dbg_pending.contains(PENDING));
    assert!(dbg_pending.contains(".."));
}
