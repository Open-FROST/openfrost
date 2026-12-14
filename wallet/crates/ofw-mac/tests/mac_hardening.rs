//! Regression tests for Commit 2 security hardening (wiping, key-up, pasteboard and Carbon).

use std::cell::Cell;

use ofw_mac::secure::{filter_direct_batch, CarbonHost, SecureInputState, CARBON_NO_ERR};
use ofw_mac::secure_keys::{can_paste_into_snapshot, read_paste_guarded, SecureKeyTracker};
use ofw_mac::text_input::{drive_batch, EventBatch, TextInputHost};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Rect, Role, Size, States, Theme,
    Widget,
};

struct RoleNode {
    id: NodeId,
    role: Role,
    states: States,
}

impl Widget for RoleNode {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 28.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, self.role, "F", b.bounds(Size::new(120.0, 28.0)));
        node.states = self.states;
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

fn snap_for(role: Role, states: States) -> (NodeId, A11ySnapshot) {
    let id = NodeId::next();
    let mut app = App::new(
        Box::new(Column::new().push(RoleNode { id, role, states })),
        Theme::light(),
    );
    let _ = app.set_focus(Some(id));
    (id, app.a11y_snapshot())
}

struct WipeHost {
    snap: A11ySnapshot,
    mut_calls: usize,
    saw_text: usize,
}

impl TextInputHost for WipeHost {
    fn snapshot(&self) -> A11ySnapshot {
        self.snap.clone()
    }
    fn focus(&self) -> Option<NodeId> {
        self.snap.focus
    }
    fn focus_changes(&self) -> u64 {
        0
    }
    fn dispatch(&mut self, _ev: Event) -> Handled {
        panic!("EventBatch::deliver must call dispatch_mut, not dispatch")
    }
    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        self.mut_calls += 1;
        if matches!(ev, Event::Text(_) | Event::Paste(_)) {
            self.saw_text += 1;
        }
        Handled::Yes
    }
    fn deliver_to_mut(&mut self, _id: NodeId, _ev: &mut Event) -> Handled {
        Handled::No
    }
    fn cancel_composition(&mut self, _owner: NodeId) {}
}

#[test]
fn event_batch_routes_through_dispatch_mut_and_skips_suppressed_text() {
    let (id, snap) = snap_for(Role::SecureTextField, States::FOCUSABLE | States::EDITABLE);
    let mut host = WipeHost {
        snap,
        mut_calls: 0,
        saw_text: 0,
    };
    let key = Event::Key {
        key: Key::Char('p'),
        mods: Mods::NONE,
        down: true,
    };
    drive_batch(
        &mut host,
        EventBatch::secure(Some(id), vec![key, Event::Text("secret".into())]),
    );
    assert_eq!(host.mut_calls, 1);
    assert_eq!(host.saw_text, 0);
}

fn key_ev(key: Key, mods: Mods, down: bool) -> Event {
    Event::Key { key, mods, down }
}

#[test]
fn secure_key_tracker_blocks_key_up_after_focus_role_or_modifier_change() {
    let editable = States::FOCUSABLE | States::EDITABLE;
    let (_, sec_snap) = snap_for(Role::SecureTextField, editable);
    let (_, plain_snap) = snap_for(Role::TextField, editable);
    let down = key_ev(Key::Char('a'), Mods::NONE, true);
    let up = key_ev(Key::Char('a'), Mods::NONE, false);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let up_ctrl = key_ev(Key::Char('a'), ctrl, false);
    let mut tracker = SecureKeyTracker::new();
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(tracker.allow_key_up(0, &sec_snap, &up, 0));
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &plain_snap, &up, 0));
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &sec_snap, &up_ctrl, 0));
    // A remounted secure widget can reuse the node id; the moved focus count still drops it.
    tracker.record_key_down(0, &sec_snap, Some(&down), 0);
    assert!(!tracker.allow_key_up(0, &sec_snap, &up, 2));
    tracker.record_key_down(0, &sec_snap, Some(&down), 2);
    tracker.clear();
    assert!(tracker.allow_key_up(0, &plain_snap, &up, 2));
}

#[test]
fn secure_key_repeat_on_plain_focus_preserves_tracking_and_blocks_key_up() {
    let editable = States::FOCUSABLE | States::EDITABLE;
    let (_, sec_snap) = snap_for(Role::SecureTextField, editable);
    let (_, plain_snap) = snap_for(Role::TextField, editable);
    let down = key_ev(Key::Char('a'), Mods::NONE, true);
    let up = key_ev(Key::Char('a'), Mods::NONE, false);
    let mut tracker = SecureKeyTracker::new();
    assert!(tracker.record_key_down_repeat(0, &sec_snap, Some(&down), false, 0));
    assert!(!tracker.record_key_down_repeat(0, &plain_snap, Some(&down), true, 1));
    assert!(!tracker.allow_key_up(0, &plain_snap, &up, 1));
    assert!(tracker.record_key_down_repeat(0, &plain_snap, Some(&down), false, 1));
}

#[test]
fn fresh_secure_press_replaces_a_stale_origin() {
    let editable = States::FOCUSABLE | States::EDITABLE;
    let (_, first) = snap_for(Role::SecureTextField, editable);
    let (_, second) = snap_for(Role::SecureTextField, editable);
    let down = key_ev(Key::Char('a'), Mods::NONE, true);
    let up = key_ev(Key::Char('a'), Mods::NONE, false);
    let mut tracker = SecureKeyTracker::new();
    // A Command chord swallowed the first release, so the first field's entry is stale.
    tracker.record_key_down(0, &first, Some(&down), 0);
    tracker.record_key_down(0, &second, Some(&down), 0);
    assert!(tracker.allow_key_up(0, &second, &up, 0));
}

fn modal_ancestor_snap(owns_ancestor: bool, focus_inside: bool) -> A11ySnapshot {
    let [root, anc, modal, inner] = [(); 4].map(|()| NodeId::next());
    let field =
        |id, name| A11yNode::new(id, Role::TextField, name, Rect::new(0.0, 0.0, 90.0, 20.0));
    let mut root_n = A11yNode::new(root, Role::Window, "W", Rect::new(0.0, 0.0, 200.0, 100.0));
    root_n.children = vec![anc];
    let (mut anc_n, mut inner_n) = (field(anc, "A"), field(inner, "I"));
    (anc_n.parent, anc_n.children) = (Some(root), vec![modal]);
    let mut modal_n = A11yNode::new(modal, Role::Dialog, "M", Rect::new(0.0, 0.0, 100.0, 30.0));
    (modal_n.parent, modal_n.children, modal_n.states) = (Some(anc), vec![inner], States::MODAL);
    if owns_ancestor {
        modal_n.relations.owns.push(anc);
    }
    inner_n.parent = Some(modal);
    for n in [&mut anc_n, &mut inner_n] {
        n.states = States::FOCUSABLE | States::EDITABLE;
    }
    A11ySnapshot {
        revision: 1,
        root,
        nodes: vec![root_n, anc_n, modal_n, inner_n],
        focus: Some(if focus_inside { inner } else { anc }),
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    }
}

#[test]
fn paste_guard_blocks_focused_field_outside_modal_scope() {
    assert!(can_paste_into_snapshot(&modal_ancestor_snap(false, true)));
    assert!(!can_paste_into_snapshot(&modal_ancestor_snap(false, false)));
}

#[test]
fn modal_owning_its_own_ancestor_does_not_widen_paste_scope() {
    assert!(can_paste_into_snapshot(&modal_ancestor_snap(true, true)));
    assert!(!can_paste_into_snapshot(&modal_ancestor_snap(true, false)));
}

#[test]
fn paste_guard_blocks_ineligible_targets() {
    let ed = States::FOCUSABLE | States::EDITABLE;
    let (_, plain) = snap_for(Role::TextField, ed);
    let mut locked = plain.clone();
    locked.locked = true;
    assert!(can_paste_into_snapshot(&plain) && !can_paste_into_snapshot(&locked));
    assert!(!can_paste_into_snapshot(
        &snap_for(Role::SecureTextField, ed).1
    ));
    assert!(!can_paste_into_snapshot(
        &snap_for(Role::TextField, ed | States::READ_ONLY).1
    ));
    assert!(!can_paste_into_snapshot(
        &snap_for(Role::TextField, ed | States::DISABLED).1
    ));
}

#[test]
fn paste_guard_skips_read_when_denied_and_wipes_on_token_change() {
    let mut reads = 0usize;
    let denied = read_paste_guarded(
        || None::<u64>,
        || {
            reads += 1;
            Some("c".into())
        },
    );
    assert!(denied.is_none() && reads == 0);
    let token = Cell::new(1u64);
    let shifted = read_paste_guarded(
        || Some(token.get()),
        || {
            token.set(2);
            Some("s".into())
        },
    );
    assert!(shifted.is_none());
}

struct FlakyCarbon {
    enable_err: i32,
    disable_err: i32,
    enables: usize,
    disables: usize,
}

impl CarbonHost for FlakyCarbon {
    fn enable_secure_input(&mut self) -> i32 {
        self.enables += 1;
        self.enable_err
    }
    fn disable_secure_input(&mut self) -> i32 {
        self.disables += 1;
        self.disable_err
    }
}

#[test]
fn secure_input_gates_direct_typing_on_enable_failure_and_retries_disable() {
    let mut state = SecureInputState::with_app_active(false);
    assert!(!state.is_app_active());
    state.set_app_active(true);
    state.set_window_key(true);
    state.set_secure_focus(true);
    let mut carbon = FlakyCarbon {
        enable_err: -50,
        disable_err: -50,
        enables: 0,
        disables: 0,
    };
    state.reconcile(&mut carbon);
    assert!(!state.allows_secure_typing());
    let char_ev = key_ev(Key::Char('x'), Mods::NONE, true);
    let tab_ev = key_ev(Key::Tab, Mods::NONE, true);
    assert!(filter_direct_batch(&state, EventBatch::secure(None, vec![char_ev])).is_none());
    assert!(filter_direct_batch(&state, EventBatch::secure(None, vec![tab_ev])).is_some());
    carbon.enable_err = CARBON_NO_ERR;
    state.reconcile(&mut carbon);
    assert!(state.allows_secure_typing());
    state.close_window();
    state.reconcile(&mut carbon);
    assert!(state.needs_disable());
    carbon.disable_err = CARBON_NO_ERR;
    state.reconcile(&mut carbon);
    assert!(!state.needs_disable() && carbon.disables == 2);
}
