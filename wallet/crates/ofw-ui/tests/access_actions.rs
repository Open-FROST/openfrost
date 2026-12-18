mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{ModalCard, ValidatingField};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yNode, A11yResult, A11yValue, Announcement,
    App, AppEffect, Column, Event, EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Role,
    Size, States, TextInfo, Theme, Widget,
};

#[test]
fn rejected_action_still_publishes_the_widget_state_it_changed() {
    let mut ids = NodeIdMap::new();
    let field = ids.id_for_key(A11yKey::widget("address"));
    let root = Column::new().push(ValidatingField::new(field));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(200.0, 100.0), 1.0);
    let _ = app.take_a11y_events();
    let before = app.a11y_snapshot().revision;

    let bad = Some(A11yValue::Text("bc1q bad".into()));
    let (result, effects) = app.perform_a11y(field, A11yAction::SetText, bad);
    assert_eq!(result, A11yResult::Rejected);
    let warning = Announcement::assertive("The address isn't valid.");
    assert!(effects.contains(&AppEffect::Announce(warning.clone())));
    let snap = app.a11y_snapshot();
    assert!(
        snap.revision > before,
        "the invalid state is a semantic change"
    );
    assert!(snap.node(field).unwrap().states.contains(States::INVALID));
    assert!(snap.events.contains(&A11yEvent::StateChanged(field)));
    assert!(snap.events.contains(&A11yEvent::Announcement(warning)));
    snap.validate().expect("published snapshot stays valid");
}

/// `GateProbe` publishes one text-bearing node and counts every action that reaches it, so a
/// test sees whether the toolkit's gate let an action through.
struct GateProbe {
    id: NodeId,
    role: Role,
    states: States,
    modal_child: Option<NodeId>,
    calls: Rc<RefCell<usize>>,
}

impl Widget for GateProbe {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let size = Size::new(160.0, 32.0);
        let mut node = A11yNode::new(self.id, self.role, "Note", b.bounds(size));
        node.states = self.states;
        // A read-only node lists no text action, as a read-only `TextField` does.
        node.actions.set_text = !self.states.contains(States::READ_ONLY);
        node.text = Some(TextInfo {
            value: "abc".into(),
            ..TextInfo::default()
        });
        Some(b.with_node(node, |b| {
            if let Some(dialog) = self.modal_child {
                let mut modal = A11yNode::new(dialog, Role::Dialog, "Approve", b.bounds(size));
                modal.states = States::MODAL;
                b.add_leaf(modal);
            }
        }))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        *self.calls.borrow_mut() += 1;
        A11yResult::Handled
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn probe_app(role: Role, states: States, modal_child: bool) -> (App, NodeId, Rc<RefCell<usize>>) {
    let (id, calls) = (NodeId::next(), Rc::new(RefCell::new(0)));
    let probe = GateProbe {
        id,
        role,
        states,
        modal_child: modal_child.then(NodeId::next),
        calls: calls.clone(),
    };
    (App::new(Box::new(probe), Theme::light()), id, calls)
}

/// `Declining` exposes Press, queues a clipboard write and a focus move when asked, can mark
/// itself busy, and then answers Unsupported.
struct Declining {
    id: NodeId,
    effects: Vec<AppEffect>,
    focus_to: Option<NodeId>,
    pending_focus: Option<Option<NodeId>>,
    marks_busy: bool,
    busy: bool,
}

impl Declining {
    fn new(id: NodeId, focus_to: Option<NodeId>) -> Declining {
        Declining {
            id,
            effects: Vec::new(),
            focus_to,
            pending_focus: None,
            marks_busy: false,
            busy: false,
        }
    }

    fn marking_busy(mut self) -> Declining {
        self.marks_busy = true;
        self
    }
}

impl Widget for Declining {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(80.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Button,
            "Copy",
            b.bounds(Size::new(80.0, 32.0)),
        );
        node.actions.press = true;
        node.states.set(States::BUSY, self.busy);
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        self.effects.push(AppEffect::Clipboard("bc1q".into()));
        self.pending_focus = self.focus_to.map(Some);
        self.busy = self.marks_busy;
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.effects)
    }
    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.pending_focus.take()
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn an_unsupported_answer_still_returns_the_effects_its_call_queued() {
    let id = NodeId::next();
    let mut app = App::new(Box::new(Declining::new(id, None)), Theme::light());
    let (result, effects) = app.perform_a11y(id, A11yAction::Press, None);
    assert_eq!(result, A11yResult::Unsupported);
    assert_eq!(effects, vec![AppEffect::Clipboard("bc1q".into())]);
}

#[test]
fn an_unsupported_answer_that_changes_state_asks_for_a_redraw() {
    let id = NodeId::next();
    let declining = Declining::new(id, None).marking_busy();
    let mut app = App::new(Box::new(declining), Theme::light());
    let (_, effects) = app.perform_a11y(id, A11yAction::Press, None);
    assert!(app
        .a11y_snapshot()
        .node(id)
        .unwrap()
        .states
        .contains(States::BUSY));
    assert!(
        effects.contains(&AppEffect::Redraw),
        "the busy state stays unpainted"
    );
}

#[test]
fn an_unsupported_answer_that_moves_focus_asks_for_a_redraw() {
    let (id, target) = (NodeId::next(), NodeId::next());
    let target_button = common::TestButton::new(
        target,
        "Sign",
        Size::new(80.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let root = Column::new()
        .push(Declining::new(id, Some(target)))
        .push(target_button);
    let mut app = App::new(Box::new(root), Theme::light());
    let (_, effects) = app.perform_a11y(id, A11yAction::Press, None);
    assert_eq!(app.focus(), Some(target));
    assert!(
        effects.contains(&AppEffect::Redraw),
        "the old focus ring stays on screen"
    );
}

#[test]
fn a_keyboard_focusable_node_exposes_and_accepts_the_focus_action() {
    let id = NodeId::next();
    let card = ModalCard::new(id, Rc::new(RefCell::new(true)), Rc::new(RefCell::new(0)));
    let mut app = App::new(Box::new(card), Theme::light());
    assert!(app.a11y_snapshot().node(id).unwrap().actions.focus);
    let (result, _) = app.perform_a11y(id, A11yAction::Focus, None);
    assert_eq!(result, A11yResult::Handled);
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn a_read_only_secure_field_rejects_text_writes_without_exposing_text() {
    let (mut app, id, calls) = probe_app(Role::SecureTextField, States::READ_ONLY, false);
    let value = Some(A11yValue::Text("new".into()));
    let (result, _) = app.perform_a11y(id, A11yAction::SetText, value);
    assert_eq!(result, A11yResult::Rejected);
    assert_eq!(*calls.borrow(), 0);
}

#[test]
fn a_focusable_ancestor_of_an_open_modal_exposes_no_action() {
    let (app, id, _) = probe_app(Role::TextField, States::FOCUSABLE, true);
    assert!(app.a11y_snapshot().node(id).unwrap().actions.is_empty());
}

#[test]
fn no_action_reaches_a_text_node_outside_the_open_modal() {
    let (mut app, id, calls) = probe_app(Role::TextField, States::EMPTY, true);
    for action in [A11yAction::SetCaret(1), A11yAction::SetSelection(0, 2)] {
        assert_eq!(app.perform_a11y(id, action, None).0, A11yResult::Rejected);
    }
    assert_eq!(*calls.borrow(), 0);
}

#[test]
fn static_text_takes_no_caret_or_selection_move_while_a_read_only_field_does() {
    for (role, answer, reached) in [
        (Role::Text, A11yResult::Unsupported, 0),
        (Role::TextField, A11yResult::Handled, 2),
    ] {
        let (mut app, id, calls) = probe_app(role, States::READ_ONLY, false);
        let listed = app.a11y_snapshot().node(id).unwrap().actions.set_text;
        assert!(!listed, "a read-only {role:?} lists no text action");
        for action in [A11yAction::SetCaret(1), A11yAction::SetSelection(0, 2)] {
            assert_eq!(app.perform_a11y(id, action, None).0, answer, "{role:?}");
        }
        assert_eq!(*calls.borrow(), reached, "{role:?}");
    }
}
