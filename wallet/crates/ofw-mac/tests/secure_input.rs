//! These tests verify Carbon secure-input balancing, secure key routing and `ImeState` redaction.

use ofw_mac::events::drain_a11y_destroyed;
use ofw_mac::secure::{plan_key_down, CarbonHost, KeyDownPlan, SecureInputState, CARBON_NO_ERR};
use ofw_mac::text_input::{EventBatch, ImeState, Utf16Range};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Column,
    Event, EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Role, Row, Size,
    States, Theme, Widget,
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

struct FakeCarbon {
    count: i32,
}

impl CarbonHost for FakeCarbon {
    fn enable_secure_input(&mut self) -> i32 {
        self.count += 1;
        assert!((0..=1).contains(&self.count));
        CARBON_NO_ERR
    }

    fn disable_secure_input(&mut self) -> i32 {
        self.count -= 1;
        assert!((0..=1).contains(&self.count));
        CARBON_NO_ERR
    }
}

#[test]
fn state_machine_never_enables_twice_or_disables_without_enabling() {
    let mut s = SecureInputState::new();
    let mut carbon = FakeCarbon { count: 0 };
    s.set_secure_focus(false);
    s.set_window_key(false);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 0);

    s.set_secure_focus(true);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 0);
    s.set_window_key(true);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 1);
    s.set_window_key(true);
    s.set_secure_focus(true);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 1);

    s.set_secure_focus(false);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 0);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 0);
}

#[test]
fn state_machine_disables_on_resign_deactivate_and_close() {
    let mut s = SecureInputState::new();
    let mut carbon = FakeCarbon { count: 0 };
    s.set_secure_focus(true);
    s.set_window_key(true);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 1);

    s.set_app_active(false);
    s.reconcile(&mut carbon);
    s.set_window_key(false);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 0);

    s.set_window_key(true);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 0);
    s.set_app_active(true);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 1);

    s.close_window();
    s.reconcile(&mut carbon);
    s.set_secure_focus(true);
    s.reconcile(&mut carbon);
    assert_eq!(carbon.count, 0);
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
    let want_s = EventBatch::secure(sec.focus, vec![key_s, Event::Text("s".into())]);
    assert_eq!(
        plan_key_down(&sec, Some(want_s.events[0].clone()), Some("s")),
        KeyDownPlan::Direct(want_s)
    );

    let enter = Event::Key {
        key: Key::Enter,
        mods: Mods::NONE,
        down: true,
    };
    let want_enter = EventBatch::secure(sec.focus, vec![enter.clone()]);
    assert_eq!(
        plan_key_down(&sec, Some(enter), Some("\r")),
        KeyDownPlan::Direct(want_enter)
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
        KeyDownPlan::Direct(EventBatch::secure(sec.focus, vec![cmd_c]))
    );
}

#[test]
fn ime_state_debug_redacts_marked_and_pending_text() {
    let snap = focused_snapshot(Role::TextField);
    let mut marked_ime = ImeState::new();
    let _ = marked_ime.set_marked_text(
        &snap,
        SECRET.into(),
        Utf16Range::new(7, 0),
        Utf16Range::NOT_FOUND,
    );
    let dbg_marked = format!("{marked_ime:?}");
    assert!(!dbg_marked.contains(SECRET));
    assert!(!format!("{marked_ime:#?}").contains(SECRET));
    assert!(dbg_marked.contains("marked: Some(..)"));
    assert!(dbg_marked.contains("pending_insert: None"));

    let mut pending_ime = ImeState::new();
    pending_ime.begin_key_down(snap.focus);
    let immediate = pending_ime.insert_text(&snap, PENDING.into(), Utf16Range::NOT_FOUND);
    assert!(immediate.is_empty());
    let dbg_pending = format!("{pending_ime:?}");
    assert!(!dbg_pending.contains(PENDING));
    assert!(!format!("{pending_ime:#?}").contains(PENDING));
    assert!(dbg_pending.contains("marked: None"));
    assert!(dbg_pending.contains("pending_insert: Some(..)"));
}

#[test]
fn frame_drain_clears_pending_a11y_events_and_releases_destroyed_ids() {
    let mut ids = NodeIdMap::new();
    let key = A11yKey::widget("panel");
    let panel_id = ids.id_for_key(key.clone());
    let root = Row::new().with_id(panel_id).with_a11y(Role::Group, "Panel");
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    let _ = app.set_root(Box::new(Row::new()));
    assert_eq!(drain_a11y_destroyed(&mut app), 1);
    assert!(app.a11y_snapshot().events.is_empty());
    assert_eq!(app.id_for_key(key), panel_id);
}
