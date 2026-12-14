//! Regression tests proving that paste eligibility follows the active modal scope: the modal's
//! physical subtree and the nodes it owns, never a physical ancestor of the modal.

use ofw_mac::secure_keys::can_paste_into_snapshot;
use ofw_ui::{A11yNode, A11ySnapshot, NodeId, Rect, Role, States};

/// `Ids` names a window holding a modal dialog with a field, a group that paints a second field,
/// and a third field outside both.
struct Ids {
    root: NodeId,
    modal: NodeId,
    inner: NodeId,
    group: NodeId,
    painted: NodeId,
    outside: NodeId,
}

impl Ids {
    fn new() -> Ids {
        let [root, modal, inner, group, painted, outside] = [(); 6].map(|()| NodeId::next());
        Ids {
            root,
            modal,
            inner,
            group,
            painted,
            outside,
        }
    }
}

fn node(id: NodeId, role: Role, parent: Option<NodeId>, children: Vec<NodeId>) -> A11yNode {
    let mut n = A11yNode::new(id, role, "N", Rect::new(0.0, 0.0, 90.0, 20.0));
    (n.parent, n.children) = (parent, children);
    if role == Role::TextField {
        n.states = States::FOCUSABLE | States::EDITABLE;
    }
    n
}

/// `snapshot` focuses `focus`, marks it focused, and returns the snapshot after `ofw-ui` accepts it.
fn snapshot(mut nodes: Vec<A11yNode>, root: NodeId, focus: NodeId) -> A11ySnapshot {
    for n in nodes.iter_mut().filter(|n| n.id == focus) {
        n.states |= States::FOCUSED;
    }
    let snap = A11ySnapshot {
        revision: 1,
        root,
        nodes,
        focus: Some(focus),
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    snap.validate().expect("the fixture is a valid snapshot");
    snap
}

/// `modal_snap` builds the `Ids` window; the modal owns the group's field when `owns_painted`.
fn modal_snap(ids: &Ids, owns_painted: bool, focus: NodeId) -> A11ySnapshot {
    let root_children = vec![ids.modal, ids.group, ids.outside];
    let mut modal = node(ids.modal, Role::Dialog, Some(ids.root), vec![ids.inner]);
    modal.states = States::MODAL;
    if owns_painted {
        modal.relations.owns.push(ids.painted);
    }
    let nodes = vec![
        node(ids.root, Role::Window, None, root_children),
        modal,
        node(ids.inner, Role::TextField, Some(ids.modal), Vec::new()),
        node(ids.group, Role::Group, Some(ids.root), vec![ids.painted]),
        node(ids.painted, Role::TextField, Some(ids.group), Vec::new()),
        node(ids.outside, Role::TextField, Some(ids.root), Vec::new()),
    ];
    snapshot(nodes, ids.root, focus)
}

#[test]
fn paste_reaches_the_modal_field_but_not_a_field_outside_the_modal() {
    let ids = Ids::new();
    assert!(can_paste_into_snapshot(&modal_snap(&ids, false, ids.inner)));
    assert!(!can_paste_into_snapshot(&modal_snap(
        &ids,
        false,
        ids.outside
    )));
}

#[test]
fn paste_reaches_a_field_the_modal_owns_from_another_group() {
    let ids = Ids::new();
    assert!(can_paste_into_snapshot(&modal_snap(
        &ids,
        true,
        ids.painted
    )));
    assert!(!can_paste_into_snapshot(&modal_snap(
        &ids,
        false,
        ids.painted
    )));
}

/// `ancestor_owning_modal_snap` builds a window, a field and inside it a modal with a field, where
/// the modal owns its own ancestor field. `ofw-ui` rejects this snapshot; the guard must still hold.
fn ancestor_owning_modal_snap(focus_inside: bool) -> A11ySnapshot {
    let [root, anc, modal, inner] = [(); 4].map(|()| NodeId::next());
    let mut modal_n = node(modal, Role::Dialog, Some(anc), vec![inner]);
    modal_n.states = States::MODAL;
    modal_n.relations.owns.push(anc);
    let mut nodes = vec![
        node(root, Role::Window, None, vec![anc]),
        node(anc, Role::TextField, Some(root), vec![modal]),
        modal_n,
        node(inner, Role::TextField, Some(modal), Vec::new()),
    ];
    let focus = if focus_inside { inner } else { anc };
    for n in nodes.iter_mut().filter(|n| n.id == focus) {
        n.states |= States::FOCUSED;
    }
    let snap = A11ySnapshot {
        revision: 1,
        root,
        nodes,
        focus: Some(focus),
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    assert!(
        snap.validate().is_err(),
        "the fixture is malformed on purpose"
    );
    snap
}

#[test]
fn a_modal_owning_its_own_ancestor_does_not_widen_paste_scope() {
    assert!(can_paste_into_snapshot(&ancestor_owning_modal_snap(true)));
    assert!(!can_paste_into_snapshot(&ancestor_owning_modal_snap(false)));
}
