//! Unit tests for exposed-value diffing of text, composition and modal state notifications.

use super::fixtures::{assert_valid, field_snapshot, numeric_snapshot, progress, range};
use crate::a11y::notify_state::{PlannedPost, PostTarget, PrevA11yState};
use ofw_ui::{A11yEvent, A11yNode, A11yValue, NodeId, Rect, Role, States, TextInfo};

fn posts_value_change(posts: &[PlannedPost], id: NodeId) -> bool {
    posts
        .iter()
        .any(|p| p.target == PostTarget::Node(id) && p.name == "AXValueChanged")
}

#[test]
fn numeric_description_changes_post_a_value_change() {
    let (root, bar) = (NodeId::next(), NodeId::next());
    let mut prev = PrevA11yState::default();
    let bar_with = |value| numeric_snapshot(root, bar, Role::ProgressBar, value);
    let _ = prev.plan_posts(&[], &bar_with(progress(Some(0.5), "")), false, false);
    // The description is added, changed and removed while the number stays the same or is unknown.
    let steps = [
        progress(Some(0.5), "1 of 2 responses"),
        progress(Some(0.5), "2 of 4 responses"),
        progress(Some(0.5), ""),
        progress(None, "Waiting"),
        progress(None, "Stalled"),
        // Only one limit changes, with and without a reading.
        range(None, (0.0, 2.0), "Stalled"),
        range(None, (-1.0, 2.0), "Stalled"),
        range(Some(0.5), (-1.0, 2.0), "Stalled"),
        range(Some(0.5), (-2.0, 2.0), "Stalled"),
        range(Some(0.5), (-2.0, 3.0), "Stalled"),
    ];
    let changed = [A11yEvent::ValueChanged(bar)];
    for value in steps {
        let posts = prev.plan_posts(&changed, &bar_with(value), false, false);
        assert!(posts_value_change(&posts, bar));
    }
}

#[test]
fn an_unknown_reading_gaining_a_description_posts_a_value_change() {
    let (root, spin) = (NodeId::next(), NodeId::next());
    let mut prev = PrevA11yState::default();
    let blank = numeric_snapshot(root, spin, Role::SpinButton, None);
    let _ = prev.plan_posts(&[], &blank, false, false);
    let unknown = numeric_snapshot(root, spin, Role::SpinButton, Some(A11yValue::unknown_int()));
    let posts = prev.plan_posts(&[A11yEvent::ValueChanged(spin)], &unknown, false, false);
    assert!(posts_value_change(&posts, spin));
}

#[test]
fn first_sync_state_events_post_a_value_change_only_when_states_set_the_value() {
    let (root, field, check) = (NodeId::next(), NodeId::next(), NodeId::next());
    let mut snap = field_snapshot(root, field, "A");
    let mut check_n = A11yNode::new(check, Role::CheckBox, "C", Rect::new(0.0, 20.0, 20.0, 20.0));
    check_n.parent = Some(root);
    check_n.states = States::CHECKED;
    snap.nodes[0].children.push(check);
    snap.nodes.push(check_n);
    assert_valid(&snap);
    // The field lost focus and the check box was checked before the first sync.
    let evs = [
        A11yEvent::StateChanged(field),
        A11yEvent::StateChanged(check),
    ];
    let posts = PrevA11yState::default().plan_posts(&evs, &snap, false, false);
    assert!(!posts_value_change(&posts, field));
    assert!(posts_value_change(&posts, check));
}

#[test]
fn text_events_post_a_value_change_only_when_the_exposed_value_changed() {
    let (root, field) = (NodeId::next(), NodeId::next());
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &field_snapshot(root, field, "A"), false, false);
    let typed = A11yEvent::TextChanged {
        id: field,
        range: (1, 1),
        inserted: "B".into(),
    };
    let undone = A11yEvent::TextChanged {
        id: field,
        range: (1, 2),
        inserted: String::new(),
    };
    let same = field_snapshot(root, field, "A");
    let posts = prev.plan_posts(&[typed.clone(), undone], &same, false, false);
    assert!(!posts_value_change(&posts, field));
    let commit = A11yEvent::CompositionCommitted {
        id: field,
        text: "A".into(),
    };
    let posts = prev.plan_posts(&[commit], &same, false, false);
    assert!(!posts_value_change(&posts, field));
    assert!(posts.iter().any(|p| p.name == "AXSelectedTextChanged"));
    let posts = prev.plan_posts(&[typed], &field_snapshot(root, field, "AB"), false, false);
    assert!(posts_value_change(&posts, field));
}

#[test]
fn a_text_change_behind_an_unchanged_explicit_value_posts_a_value_change() {
    let (root, field) = (NodeId::next(), NodeId::next());
    let with_text = |value: &str| {
        let mut snap = field_snapshot(root, field, "Summary");
        let caret = 2;
        snap.nodes[1].text = Some(TextInfo {
            value: value.into(),
            caret,
            selection: (caret, caret),
            ..TextInfo::default()
        });
        assert_valid(&snap);
        snap
    };
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &with_text("ab"), false, false);
    let typed = A11yEvent::TextChanged {
        id: field,
        range: (1, 2),
        inserted: "c".into(),
    };
    let posts = prev.plan_posts(&[typed], &with_text("ac"), false, false);
    assert!(posts_value_change(&posts, field));
}

#[test]
fn coalesced_modal_state_burst_still_posts_a_checkbox_value_change() {
    let (root, field) = (NodeId::next(), NodeId::next());
    let mut snap = field_snapshot(root, field, "");
    (snap.nodes[1].role, snap.nodes[1].value) = (Role::CheckBox, None);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    snap.nodes[1].states = ofw_ui::States::CHECKED;
    let posts = prev.plan_posts(&[A11yEvent::StateChanged(field)], &snap, false, true);
    assert!(posts_value_change(&posts, field));
}

#[test]
fn controls_returning_from_behind_a_modal_post_no_value_change() {
    let [root, field, button] = [(); 3].map(|()| NodeId::next());
    let mut snap = field_snapshot(root, field, "0 BTC");
    snap.nodes[0].children.push(button);
    let mut button_n = A11yNode::new(button, Role::Button, "B", Rect::new(0.0, 0.0, 10.0, 10.0));
    button_n.parent = Some(root);
    snap.nodes.push(button_n);
    assert_valid(&snap);
    let burst = [
        A11yEvent::StateChanged(field),
        A11yEvent::StateChanged(button),
    ];
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    for hidden in [true, false] {
        for node in &mut snap.nodes[1..] {
            node.states.set(ofw_ui::States::INACCESSIBLE, hidden);
        }
        let posts = prev.plan_posts(&burst, &snap, false, true);
        assert!(!posts.iter().any(|p| p.name == "AXValueChanged"));
    }
    snap.nodes[1].value = None;
    let posts = prev.plan_posts(&[A11yEvent::ValueChanged(field)], &snap, false, false);
    assert!(posts_value_change(&posts, field));
}

#[test]
fn hiding_the_path_to_an_active_item_keeps_focus_on_its_container() {
    let [root, list, group, item] = [(); 4].map(|()| NodeId::next());
    let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
    let mut snap = field_snapshot(root, list, "");
    (snap.nodes[1].role, snap.nodes[1].value) = (Role::List, None);
    snap.nodes[1].children = vec![group];
    snap.nodes[1].relations.active_descendant = Some(item);
    let mut group_n = A11yNode::new(group, Role::Group, "G", rect);
    (group_n.parent, group_n.children) = (Some(list), vec![item]);
    let mut item_n = A11yNode::new(item, Role::ListItem, "I", rect);
    item_n.parent = Some(group);
    snap.nodes.extend([group_n, item_n]);
    (snap.focus, snap.active_descendant) = (Some(list), Some(item));
    snap.nodes[1].states = ofw_ui::States::FOCUSABLE | ofw_ui::States::FOCUSED;
    assert_valid(&snap);
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    for (hidden, want) in [(true, list), (false, item)] {
        snap.nodes[2]
            .states
            .set(ofw_ui::States::INACCESSIBLE, hidden);
        let posts = prev.plan_posts(&[], &snap, false, false);
        assert_eq!(focus_target(&posts), Some(PostTarget::Node(want)));
    }
}

fn focus_target(posts: &[PlannedPost]) -> Option<PostTarget> {
    let post = posts.iter().find(|p| p.name == "AXFocusedUIElementChanged");
    post.map(|p| p.target)
}

#[test]
fn gaining_or_losing_text_posts_a_value_change_without_an_event() {
    let (root, field) = (NodeId::next(), NodeId::next());
    let mut snap = field_snapshot(root, field, "");
    snap.nodes[1].value = None;
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &snap, false, false);
    let ready = ofw_ui::TextInfo {
        value: "Ready".into(),
        ..ofw_ui::TextInfo::default()
    };
    for text in [Some(ready), None] {
        snap.nodes[1].text = text;
        let posts = prev.plan_posts(&[], &snap, false, false);
        assert!(posts_value_change(&posts, field));
    }
    let posts = prev.plan_posts(&[], &snap, false, false);
    assert!(!posts_value_change(&posts, field));
}

#[test]
fn same_filtered_range_text_does_not_post_a_value_change() {
    let (root, field) = (NodeId::next(), NodeId::next());
    let mut snap = field_snapshot(root, field, "Summary");
    let mut prev = PrevA11yState::default();
    for ch in ["\u{202e}", "\u{200b}", "\n"] {
        snap.nodes[1].text = Some(TextInfo {
            value: ch.into(),
            ..TextInfo::default()
        });
        let posts = prev.plan_posts(&[], &snap, false, false);
        assert!(!posts_value_change(&posts, field));
    }
}
