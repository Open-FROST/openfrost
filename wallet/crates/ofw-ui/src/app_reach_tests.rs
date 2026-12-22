//! Unit tests for the reach of each widget in a publish.

use std::any::TypeId;
use std::collections::BTreeSet;

use super::{reach_of, Secure};
use crate::access::{A11yNode, NodeId, NodeIdMap, Role, States};
use crate::access_record::{Records, WidgetRecord};
use crate::app_secure::secure_widgets;
use crate::geometry::Rect;
use crate::layout::Column;
use crate::widget::Widget;

/// `widget` records a widget under `raw` that published `own` and was placed under `anchor`.
fn widget(raw: NodeId, own: &[NodeId], anchor: Option<NodeId>) -> WidgetRecord {
    WidgetRecord {
        origin: crate::geometry::Point::ZERO,
        raw,
        type_id: TypeId::of::<()>(),
        parent: None,
        kids: Vec::new(),
        own: own.to_vec(),
        anchor,
        stops: Vec::new(),
        completed: true,
    }
}

/// `tree` records a root without nodes and its children `kids`, in order.
fn tree(root_id: NodeId, kids: Vec<WidgetRecord>) -> Records {
    let mut records = Records::default();
    let root = widget(root_id, &[], None);
    let root = records.enter(
        None,
        WidgetRecord {
            kids: vec![None; kids.len()],
            ..root
        },
    );
    for (slot, kid) in kids.into_iter().enumerate() {
        let own = kid.own.clone();
        let index = records.enter(Some((root, slot)), kid);
        own.into_iter().for_each(|id| records.publish(index, id));
    }
    records
}

fn plain(id: NodeId, states: States) -> A11yNode {
    let mut node = A11yNode::new(id, Role::Button, "Part", Rect::ZERO);
    node.states = states;
    node
}

#[test]
fn a_widget_placed_under_a_sealed_node_is_secure_and_takes_no_keys() {
    let root = Column::new();
    let (field, under) = (NodeId::next(), NodeId::next());
    let records = tree(
        root.id(),
        vec![
            widget(NodeId::next(), &[field], None),
            widget(under, &[], Some(field)),
        ],
    );
    let mut secure_field = plain(field, States::FOCUSABLE);
    secure_field.role = Role::SecureTextField;
    let nodes = [secure_field];
    let sealed: BTreeSet<NodeId> = [field].into();
    let ids = secure_widgets(&root, &records, &[], &NodeIdMap::new(), &sealed);
    assert!(ids.contains(&under), "the anchored widget stayed plain");
    let secure = Secure {
        ids: &ids,
        nodes: &sealed,
    };
    let reach = reach_of(&records, &nodes, secure);
    assert!(
        !reach.takes_keys(2),
        "a widget under a sealed node took keys"
    );
}

/// `plain_publish` holds nothing secure.
fn plain_publish() -> Secure<'static> {
    static NONE: BTreeSet<NodeId> = BTreeSet::new();
    Secure {
        ids: &NONE,
        nodes: &NONE,
    }
}

#[test]
fn a_widget_without_nodes_takes_the_region_of_its_anchor() {
    let (dialog, outside) = (NodeId::next(), NodeId::next());
    let (inner, outer) = (NodeId::next(), NodeId::next());
    let records = tree(
        NodeId::next(),
        vec![
            widget(NodeId::next(), &[dialog, outside], None),
            widget(inner, &[], Some(dialog)),
            widget(outer, &[], Some(outside)),
        ],
    );
    let nodes = [
        plain(dialog, States::MODAL),
        plain(outside, States::INACCESSIBLE),
    ];
    let reach = reach_of(&records, &nodes, plain_publish());
    assert!(
        reach.takes_keys(2) && reach.routes_pointer(2),
        "the inner widget lost its input"
    );
    assert!(
        !reach.takes_keys(3) && !reach.routes_pointer(3),
        "the outer widget got input"
    );
    assert!(
        !reach.takes_keys(1) && reach.routes_pointer(1),
        "the publisher across took keys"
    );
}
