//! Unit tests for notifications whose meaning depends on the role: the value a column header
//! exposes and a radio button's Boolean value.

use super::fixtures::{node_with, range, snap_with, table_part};
use crate::a11y::notify_state::{PlannedPost, PostTarget, PrevA11yState};
use crate::a11y::value::is_child_selected;
use ofw_ui::{A11yEvent, A11ySnapshot, A11yValue, NodeId, Role, SortDirection};

/// `header_snapshot` publishes a window holding one column header with `value` and `sort`.
fn header_snapshot(
    (r, hdr): (NodeId, NodeId),
    value: Option<A11yValue>,
    sort: Option<SortDirection>,
) -> A11ySnapshot {
    let mut hdr_n = node_with(hdr, Role::ColumnHeader, "Amount", vec![]);
    let mut info = table_part(1, 1, None, Some(0));
    (info.sort, hdr_n.value) = (sort, value);
    hdr_n.table_info = Some(info);
    let window = node_with(r, Role::Window, "W", vec![hdr]);
    snap_with(r, vec![window, hdr_n], None)
}

#[test]
fn a_header_posts_its_description_and_limit_changes_but_not_a_sort_change() {
    let ids = (NodeId::next(), NodeId::next());
    let mut prev = PrevA11yState::default();
    let first = header_snapshot(ids, Some(A11yValue::int(3, "3")), None);
    let _ = prev.plan_posts(&[], &first, false, false);
    let (sorted, queued) = (
        Some(SortDirection::Ascending),
        [A11yEvent::ValueChanged(ids.1)],
    );
    let steps = [
        (Some(A11yValue::int(4, "4")), None, &[][..], true),
        (range(None, (0.0, 9.0), "4"), None, &[][..], true),
        (range(None, (0.0, 5.0), "4"), None, &[][..], true),
        (range(None, (0.0, 5.0), "4"), sorted, &queued[..], false),
    ];
    for (value, sort, events, posts_value) in steps {
        let posts = prev.plan_posts(events, &header_snapshot(ids, value, sort), false, false);
        let posted = posts.iter().any(|p| p.name == "AXValueChanged");
        assert_eq!(posted, posts_value);
    }
}

#[test]
fn a_boolean_radio_value_selects_the_radio_in_its_group() {
    let [r, grp, radio] = [(); 3].map(|()| NodeId::next());
    let with = |on: bool| {
        let mut radio_n = node_with(radio, Role::RadioButton, "Fast", vec![]);
        radio_n.value = Some(A11yValue::Bool(on));
        let group = node_with(grp, Role::Group, "Speed", vec![radio]);
        snap_with(
            r,
            vec![node_with(r, Role::Window, "W", vec![grp]), group, radio_n],
            None,
        )
    };
    let mut prev = PrevA11yState::default();
    let _ = prev.plan_posts(&[], &with(false), false, false);
    let on = with(true);
    assert!(is_child_selected(on.node(radio).expect("radio")));
    let posts = prev.plan_posts(&[], &on, false, false);
    let names_group = |p: &PlannedPost| p.target == PostTarget::Node(grp);
    let selection = |p: &&PlannedPost| p.name == "AXSelectedChildrenChanged";
    assert!(posts.iter().filter(selection).any(names_group));
}
