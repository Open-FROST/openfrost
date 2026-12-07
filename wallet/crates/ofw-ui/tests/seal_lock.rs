//! These tests verify that a build locks the window when it gives the snapshot root's id or a
//! modal node's id to a second node, or when its seal would take a modal node. The snapshot can't
//! lose its root, and a modal node keeps the background out of reach.

mod lock_support;
mod publisher_support;
mod script_support;
mod secret_support;

use lock_support::{assert_input_dropped, assert_locked};
use ofw_ui::{A11yAction, A11yBuilder, A11yNode, App, Column, NodeId, Role, States, Theme};
use publisher_support::{node, queue_secret, writes_clipboard, PART_SIZE};
use script_support::{button, script, secure, wrap, Script, Wrap};

/// `window` builds a window node under `id` with `states`.
fn window(id: NodeId, states: States) -> impl Fn(&A11yBuilder) -> A11yNode {
    move |b| {
        let mut root = A11yNode::new(id, Role::Window, "Unlock", b.bounds(PART_SIZE));
        root.states = states;
        root
    }
}

/// `dialog` builds a modal dialog under `id`.
fn dialog(id: NodeId, b: &A11yBuilder) -> A11yNode {
    let mut modal = A11yNode::new(id, Role::Dialog, "Enter PIN", b.bounds(PART_SIZE));
    modal.states = States::MODAL;
    modal
}

#[test]
fn stop_owner_under_a_window_root_its_field_takes_the_id_of_cannot_write() {
    let root = NodeId::next();
    let owner = Wrap {
        stops: vec![root],
        ..wrap(
            |b| node(NodeId::next(), Role::Group, b),
            vec![Box::new(script(move |b| {
                Some(b.add_leaf(secure(root, &[], b)))
            }))],
        )
    };
    let (owner_id, queued) = (owner.id, owner.queued.clone());
    let host = wrap(window(root, States::EMPTY), vec![Box::new(owner)]);
    let mut app = App::new(Box::new(host), Theme::light());
    assert_locked(&app);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    assert_input_dropped(&mut app, &[root, owner_id]);
}

#[test]
fn focusable_window_root_whose_id_a_secure_stop_takes_takes_no_focus() {
    let root = NodeId::next();
    let field = Script {
        id: root,
        stops: vec![root],
        ..script(move |b| Some(b.add_leaf(secure(root, &[], b))))
    };
    let host = wrap(window(root, States::FOCUSABLE), vec![Box::new(field)]);
    let mut app = App::new(Box::new(host), Theme::light());
    assert_locked(&app);
    assert!(!app.set_focus(Some(root)).0, "the stop took plain focus");
}

#[test]
fn modal_dialog_whose_id_its_own_secure_field_takes_keeps_the_background_out() {
    let (modal, background) = (NodeId::next(), NodeId::next());
    let pin = script(move |b| Some(b.add_leaf(secure(modal, &[], b))));
    let root = Column::new()
        .push(button(background))
        .push(wrap(move |b| dialog(modal, b), vec![Box::new(pin)]));
    let mut app = App::new(Box::new(root), Theme::light());
    assert_locked(&app);
    assert!(!app.set_focus(Some(background)).0);
    assert_input_dropped(&mut app, &[background, modal]);
}

/// `owned_modal` publishes a field that owns a group, and a modal dialog inside the group. A
/// group outside them names the dialog as its active descendant when `active` is set.
fn owned_modal(dialog_id: NodeId, active: bool) -> Script {
    let (group, outer) = (NodeId::next(), NodeId::next());
    script(move |b| {
        let field = b.add_leaf(secure(NodeId::next(), &[group], b));
        let mut around = node(outer, Role::Group, b);
        around.relations.active_descendant = active.then_some(dialog_id);
        b.with_node(around, |b| {
            b.with_node(node(group, Role::Group, b), |b| {
                b.add_leaf(dialog(dialog_id, b));
            });
        });
        Some(field)
    })
}

#[test]
fn modal_inside_a_group_a_field_owns_locks_the_window() {
    for active in [false, true] {
        let (modal, background) = (NodeId::next(), NodeId::next());
        let root = Column::new()
            .push(button(background))
            .push(owned_modal(modal, active));
        let mut app = App::new(Box::new(root), Theme::light());
        assert_locked(&app);
        assert_input_dropped(&mut app, &[background, modal]);
    }
}

#[test]
fn modal_secure_field_beside_a_plain_node_on_its_id_takes_no_selection() {
    let pin = NodeId::next();
    let modal_pin = script(move |b| {
        let mut field = secure(pin, &[], b);
        field.states.insert(States::MODAL);
        Some(b.add_leaf(field))
    });
    let copy = script(move |b| Some(b.add_leaf(node(pin, Role::Text, b))));
    let mut app = App::new(
        Box::new(Column::new().push(modal_pin).push(copy)),
        Theme::light(),
    );
    assert_locked(&app);
    for action in [A11yAction::SetCaret(0), A11yAction::SetSelection(0, 10)] {
        let (result, _) = app.perform_a11y(pin, action, None);
        assert_ne!(result, ofw_ui::A11yResult::Handled);
    }
}
