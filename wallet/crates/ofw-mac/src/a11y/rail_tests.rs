use super::*;
use crate::a11y::value::selection_target;
use ofw_ui::{NodeId, Rect};

#[test]
fn a_rail_can_own_a_button_under_an_inaccessible_wrapper() {
    let [root, rail, wrapper, button] = [(); 4].map(|()| NodeId::next());
    let make = |id, role| A11yNode::new(id, role, "Name", Rect::new(0.0, 0.0, 100.0, 30.0));
    let mut window = make(root, Role::Window);
    window.children = vec![rail, wrapper];
    let mut nav = make(rail, Role::Navigation);
    nav.parent = Some(root);
    nav.relations.owns.push(button);
    let mut group = make(wrapper, Role::Group);
    group.parent = Some(root);
    group.states.insert(States::INACCESSIBLE);
    group.children.push(button);
    let mut item = make(button, Role::Button);
    item.parent = Some(wrapper);
    item.states.insert(States::SELECTED);
    let snap = A11ySnapshot {
        revision: 1,
        root,
        nodes: vec![window, nav, group, item],
        focus: None,
        active_descendant: None,
        events: vec![],
        locked: false,
    };
    snap.validate().unwrap();
    check_owned(&snap, rail, button);
}

fn check_owned(snap: &A11ySnapshot, rail: NodeId, button: NodeId) {
    let tree = EffectiveTree::build(snap);
    let item = snap.node(button).unwrap();
    assert_eq!(tree.children_of(rail), &[button]);
    let selector = sel(c"isAccessibilitySelected");
    assert_eq!(table_selector_allowed(snap, item, selector), Some(true));
    assert_eq!(
        selection_target(snap, &tree, item),
        Some((rail, "AXSelectedChildrenChanged"))
    );
}
