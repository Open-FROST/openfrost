//! These tests verify that the seal keeps the snapshot root and a modal node as a hollow shell
//! when a secure contest takes their id. The tree keeps its root, modal isolation holds, and every
//! widget tied to the shell stays secure.

mod publisher_support;
mod script_support;

use ofw_ui::{
    A11yAction, A11yNode, A11yResult, App, Column, Event, Handled, NodeId, Role, States, Theme,
    Widget,
};
use publisher_support::{node, queue_secret, writes_clipboard, PART_SIZE};
use script_support::{script, secure, wrap, Script, Wrap};

/// `window` builds a window node under `id` with `states`.
fn window(id: NodeId, states: States) -> impl Fn(&ofw_ui::A11yBuilder) -> A11yNode {
    move |b| {
        let mut root = A11yNode::new(id, Role::Window, "Unlock", b.bounds(PART_SIZE));
        root.states = states;
        root
    }
}

/// `assert_hollow` checks that the tree is valid and that the node `id` stays with `role` but
/// without the name `named`, focus or any secure field.
fn assert_hollow(app: &App, id: NodeId, role: Role, named: &str) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    let shell = snap.node(id).expect("the shell stays");
    assert_eq!(shell.role, role);
    assert_ne!(shell.name, named, "the shell kept its name");
    assert!(!shell.states.contains(States::FOCUSABLE));
    assert!(!snap.nodes.iter().any(|n| n.role == Role::SecureTextField));
}

#[test]
fn stop_owner_under_a_window_root_its_field_contests_cannot_write() {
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
    assert_hollow(&app, root, Role::Window, "Unlock");

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    let (_, fx) = app.deliver_to(root, Event::MenuCommand(1));
    assert!(!writes_clipboard(&fx));
    let (_, fx) = app.deliver_to(owner_id, Event::MenuCommand(1));
    assert!(!writes_clipboard(&fx));
}

#[test]
fn focusable_window_root_a_secure_stop_contests_takes_no_focus() {
    let root = NodeId::next();
    let field = Script {
        id: root,
        stops: vec![root],
        ..script(move |b| Some(b.add_leaf(secure(root, &[], b))))
    };
    let host = wrap(window(root, States::FOCUSABLE), vec![Box::new(field)]);
    let mut app = App::new(Box::new(host), Theme::light());
    assert_hollow(&app, root, Role::Window, "Unlock");
    assert!(!app.set_focus(Some(root)).0, "the stop took plain focus");
}

#[test]
fn plain_contest_inside_a_contested_window_root_keeps_both_nodes() {
    let (root, shared) = (NodeId::next(), NodeId::next());
    let button = move || -> Box<dyn Widget> {
        Box::new(script(move |b| {
            Some(b.add_leaf(node(shared, Role::Button, b)))
        }))
    };
    let field = script(move |b| Some(b.add_leaf(secure(root, &[], b))));
    let children = vec![button(), Box::new(field), button()];
    let app = App::new(
        Box::new(wrap(window(root, States::EMPTY), children)),
        Theme::light(),
    );
    assert_hollow(&app, root, Role::Window, "Unlock");
    let snap = app.a11y_snapshot();
    let buttons = snap.nodes.iter().filter(|n| n.role == Role::Button);
    assert_eq!(
        buttons.count(),
        2,
        "the seal took an unrelated plain contest"
    );
}

#[test]
fn modal_dialog_its_own_secure_field_contests_keeps_the_background_out() {
    let (dialog, background) = (NodeId::next(), NodeId::next());
    let button = script(move |b| {
        let mut button = node(background, Role::Button, b);
        button.states = States::FOCUSABLE;
        button.actions.press = true;
        Some(b.add_leaf(button))
    });
    let modal = move |b: &ofw_ui::A11yBuilder| {
        let mut modal = A11yNode::new(dialog, Role::Dialog, "Enter PIN", b.bounds(PART_SIZE));
        modal.states = States::MODAL;
        modal
    };
    let pin = script(move |b| Some(b.add_leaf(secure(dialog, &[], b))));
    let root = Column::new()
        .push(button)
        .push(wrap(modal, vec![Box::new(pin)]));
    let mut app = App::new(Box::new(root), Theme::light());
    let snap = app.a11y_snapshot();
    let behind = snap.node(background).expect("the background button stays");
    assert!(behind.states.contains(States::INACCESSIBLE));
    assert!(!app.set_focus(Some(background)).0);
    assert_ne!(
        app.deliver_to(background, Event::MenuCommand(1)).0,
        Handled::Yes
    );
    let (result, _) = app.perform_a11y(background, A11yAction::Press, None);
    assert_eq!(result, A11yResult::Rejected);
    assert!(snap.node(dialog).unwrap().states.contains(States::MODAL));
    assert_hollow(&app, dialog, Role::Dialog, "Enter PIN");
}

#[test]
fn modal_inside_a_group_a_field_owns_moves_under_the_root() {
    let (group, dialog, background) = (NodeId::next(), NodeId::next(), NodeId::next());
    let button = script(move |b| Some(b.add_leaf(node(background, Role::Button, b))));
    let host = script(move |b| {
        let field = b.add_leaf(secure(NodeId::next(), &[group], b));
        b.with_node(node(group, Role::Group, b), |b| {
            let mut modal = node(dialog, Role::Dialog, b);
            modal.states = States::MODAL;
            b.add_leaf(modal);
        });
        Some(field)
    });
    let app = App::new(
        Box::new(Column::new().push(button).push(host)),
        Theme::light(),
    );
    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    assert!(snap.node(group).is_none(), "the owned group stayed");
    let shell = snap.node(dialog).expect("the modal stays");
    assert_eq!(shell.parent, Some(snap.root));
    let behind = snap.node(background).expect("the background button stays");
    assert!(behind.states.contains(States::INACCESSIBLE));
}
