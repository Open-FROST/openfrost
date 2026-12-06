//! These tests verify that a contest over an id seals every node in it when the contest touches a
//! secure field. A relation names a node by its id, so it can't tell the nodes in a contest apart.
//! No node in such a contest stays published, and every widget that published one stays secure.

mod publisher_support;
mod script_support;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{A11yNode, App, Column, NodeId, Role, States, Theme, Widget};
use publisher_support::{node, PART_SIZE};
use script_support::{assert_sealed, mount, script, secret, secure, Script};
use table_support::{sample_columns, SharedTable, TestModel, VIEWPORT};

#[test]
fn second_field_on_an_id_a_field_owns_leaves_no_secret_published() {
    let (field, owned) = (NodeId::next(), NodeId::next());
    let owner = script(move |b| Some(b.add_leaf(secure(field, &[owned], b))));
    let helper = script(move |b| Some(b.add_leaf(secret(owned, b))));
    let second = script(move |b| Some(b.add_leaf(secure(owned, &[], b))));
    let (mut app, queues) = mount(vec![owner, helper, second]);
    assert!(app.a11y_snapshot().node(owned).is_none());
    assert_sealed(&mut app, &queues);
}

#[test]
fn plain_node_before_an_owned_echo_on_its_id_leaves_no_secret_published() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Group, b))));
    let echoing = script(move |b| {
        let id = b.add_leaf(secure(field, &[echo], b));
        b.add_leaf(secret(echo, b));
        Some(id)
    });
    let (mut app, queues) = mount(vec![copy, echoing]);
    assert!(app.a11y_snapshot().node(echo).is_none());
    assert_sealed(&mut app, &queues);
}

#[test]
fn owned_echo_a_helper_publishes_after_a_plain_node_on_its_id_stays_sealed() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Text, b))));
    let owner = script(move |b| Some(b.add_leaf(secure(field, &[echo], b))));
    let helper = script(move |b| Some(b.add_leaf(secret(echo, b))));
    let (mut app, queues) = mount(vec![copy, owner, helper]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn plain_node_on_an_id_a_node_inside_a_field_owns_leaves_no_secret_published() {
    let (field, group, echo) = (NodeId::next(), NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Group, b))));
    let echoing = script(move |b| {
        let id = b.with_node(secure(field, &[], b), |b| {
            let mut inner = node(group, Role::Group, b);
            inner.relations.owns.push(echo);
            b.add_leaf(inner);
        });
        b.add_leaf(secret(echo, b));
        Some(id)
    });
    let (mut app, queues) = mount(vec![copy, echoing]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn echo_on_the_id_of_a_fields_ancestor_it_owns_stays_sealed() {
    let (holder, field) = (NodeId::next(), NodeId::next());
    let host = script(move |b| {
        Some(b.with_node(node(holder, Role::Group, b), |b| {
            b.add_leaf(secure(field, &[holder], b));
            b.add_leaf(secret(holder, b));
        }))
    });
    let (mut app, queues) = mount(vec![host]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn contest_a_sealed_contest_owns_is_sealed_too() {
    let (group, echo) = (NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Text, b))));
    let echoing = script(move |b| {
        let mut owner = node(group, Role::Group, b);
        owner.relations.owns.push(echo);
        b.add_leaf(owner);
        let field = b.add_leaf(secure(group, &[], b));
        b.add_leaf(secret(echo, b));
        Some(field)
    });
    let (mut app, queues) = mount(vec![copy, echoing]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn second_field_on_an_owned_echos_live_id_leaves_no_secret_published() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let echoing = script(move |b| {
        let id = b.add_leaf(secure(field, &[], b));
        let live = b.add_leaf(secret(echo, b));
        b.node_mut(id)?.relations.owns.push(live);
        Some(id)
    });
    let copy = script(move |b| Some(b.add_leaf(secure(echo, &[], b))));
    let (mut app, queues) = mount(vec![echoing, copy]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn modal_popup_on_a_background_buttons_id_lets_no_background_node_escape() {
    let (taken, dialog) = (NodeId::next(), NodeId::next());
    let button = script(move |b| {
        let mut button = node(taken, Role::Button, b);
        button.states = States::FOCUSABLE;
        Some(b.add_leaf(button))
    });
    let host = script(move |b| {
        let popup = b.add_leaf(secure(taken, &[], b));
        let mut modal = node(dialog, Role::Dialog, b);
        modal.states = States::MODAL;
        modal.relations.owns.push(popup);
        Some(b.add_leaf(modal))
    });
    let (mut app, queues) = mount(vec![button, host]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(taken).is_none());
    let outside = snap.nodes.iter().filter(|n| n.id != dialog);
    for n in outside.filter(|n| n.role != Role::Window) {
        assert!(
            n.states.contains(States::INACCESSIBLE),
            "{:?} escaped",
            n.id
        );
    }
    assert!(!app.set_focus(Some(taken)).0);
    assert_sealed(&mut app, &queues);
}

#[test]
fn chained_contests_over_a_table_header_leave_none_of_their_nodes_published() {
    let model = TestModel::generated(3, Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Rc::new(RefCell::new(Table::new(sample_columns(), Box::new(model))));
    let header = Rc::new(Cell::new(None));
    let target = header.clone();
    let pair = script(move |b| {
        let first = b.add_leaf(secure(target.get()?, &[], b));
        b.add_leaf(secure(first, &[], b));
        Some(first)
    });
    let queues = vec![pair.queued.clone()];
    let root = Column::new()
        .push_flex(1.0, SharedTable(table.clone()))
        .push(pair);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(VIEWPORT, 1.0);
    let id = table.borrow().focus_stops()[0];
    header.set(Some(id));
    let _ = app.update_root(|_, _| ());

    let snap = app.a11y_snapshot();
    assert!(snap.node(id).is_none(), "the header row stayed");
    let fields = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::SecureTextField);
    assert_eq!(fields.count(), 0, "a contested field stayed");
    assert_sealed(&mut app, &queues);
}

#[test]
fn secure_field_on_the_window_roots_id_leaves_the_root_in_place() {
    let window = NodeId::next();
    let host = script(move |b| {
        let root = A11yNode::new(window, Role::Window, "Window", b.bounds(PART_SIZE));
        Some(b.with_node(root, |b| {
            b.add_leaf(secure(window, &[], b));
        }))
    });
    let (mut app, queues) = mount(vec![host]);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.root, window);
    assert!(!snap.nodes.iter().any(|n| n.role == Role::SecureTextField));
    assert_sealed(&mut app, &queues);
}

#[test]
fn secure_stop_after_a_plain_node_with_its_id_takes_no_focus() {
    let taken = NodeId::next();
    let copy = script(move |b| Some(b.add_leaf(node(taken, Role::Group, b))));
    let owner = Script {
        id: taken,
        stops: vec![taken],
        ..script(move |b| Some(b.add_leaf(secure(taken, &[], b))))
    };
    let (mut app, queues) = mount(vec![copy, owner]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(taken).is_none());
    assert!(
        !snap.nodes.iter().any(|n| n.name == "Part"),
        "a node stayed"
    );
    assert!(!app.set_focus(Some(taken)).0);
    assert_sealed(&mut app, &queues);
}

#[test]
fn plain_contest_beside_a_hint_that_owns_its_own_group_keeps_both_nodes() {
    let [field, field_group, hint, hint_group, shared] = [(); 5].map(|_| NodeId::next());
    let tangled = script(move |b| {
        let owner = secure(field, &[hint], b);
        let mut tangle = node(hint, Role::Text, b);
        tangle.relations.owns = vec![field_group, hint_group];
        b.with_node(node(field_group, Role::Group, b), |b| {
            b.add_leaf(owner);
        });
        b.with_node(node(hint_group, Role::Group, b), |b| {
            b.add_leaf(tangle);
            b.add_leaf(node(shared, Role::Button, b));
            b.add_leaf(node(shared, Role::Button, b));
        });
        None
    });
    let (app, _) = mount(vec![tangled]);
    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    let kept = [field, field_group, hint_group].map(|id| snap.node(id).is_some());
    assert_eq!(kept, [true; 3]);
    assert!(snap.node(hint).is_none(), "the owned hint stayed");
    let buttons = snap.nodes.iter().filter(|n| n.role == Role::Button);
    assert_eq!(
        buttons.count(),
        2,
        "the seal took an unrelated plain contest"
    );
}
