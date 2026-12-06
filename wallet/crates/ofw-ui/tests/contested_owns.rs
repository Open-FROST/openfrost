//! These tests verify that no node owns a contested id. A relation names a node by its id, so it
//! can't tell the nodes of a contest apart, and an owner could take in the wrong one.

mod publisher_support;
mod script_support;

use ofw_ui::{A11yAction, A11yResult, App, Column, Event, Handled, NodeId, Role, States, Theme};
use publisher_support::node;
use script_support::script;

#[test]
fn modal_that_owns_a_popup_on_a_background_buttons_id_keeps_the_button_out() {
    let (taken, dialog) = (NodeId::next(), NodeId::next());
    let button = script(move |b| {
        let mut button = node(taken, Role::Button, b);
        button.states = States::FOCUSABLE;
        button.actions.press = true;
        Some(b.add_leaf(button))
    });
    let host = script(move |b| {
        let mut modal = node(dialog, Role::Dialog, b);
        modal.states = States::MODAL;
        modal.relations.owns.push(taken);
        let id = b.add_leaf(modal);
        b.add_leaf(node(taken, Role::Menu, b));
        Some(id)
    });
    let mut app = App::new(
        Box::new(Column::new().push(button).push(host)),
        Theme::light(),
    );
    let snap = app.a11y_snapshot();
    snap.validate().expect("the tree is valid");
    let behind = snap.node(taken).expect("the background button stays");
    assert_eq!(behind.role, Role::Button);
    assert!(
        behind.states.contains(States::INACCESSIBLE),
        "the button escaped"
    );
    assert!(!app.set_focus(Some(taken)).0);
    assert_ne!(app.deliver_to(taken, Event::MenuCommand(1)).0, Handled::Yes);
    let (result, _) = app.perform_a11y(taken, A11yAction::Press, None);
    assert_eq!(result, A11yResult::Rejected);
}
