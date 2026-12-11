//! Unit tests for the records a build keeps of each widget it places.

use std::cell::Cell;

use super::{Records, WidgetRecord};
use crate::access::{A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, NodeIdMap, Role};
use crate::access_id::NodeId;
use crate::event::{Event, Handled};
use crate::geometry::{Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

/// `Part` publishes a group under `node` when it has one, and its children inside that group.
/// It places the children in `first` before the others. With `peek` set, it then tries to reach
/// that node through `node_mut` and records whether it could.
struct Part {
    id: NodeId,
    node: Option<NodeId>,
    stops: Vec<NodeId>,
    kids: Vec<Part>,
    first: Vec<usize>,
    peek: Option<NodeId>,
    reached: Cell<Option<bool>>,
}

fn part(id: NodeId, node: Option<NodeId>, kids: Vec<Part>) -> Part {
    Part {
        id,
        node,
        stops: Vec::new(),
        kids,
        first: Vec::new(),
        peek: None,
        reached: Cell::new(None),
    }
}

impl Part {
    fn build_inside(&self, b: &mut A11yBuilder) {
        for &slot in &self.first {
            let _ = b.build_child(&self.kids[slot]);
        }
        if let Some(peek) = self.peek {
            self.reached.set(Some(b.node_mut(peek).is_some()));
        }
    }
}

impl Widget for Part {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::ZERO
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let Some(id) = self.node else {
            self.build_inside(b);
            return None;
        };
        let group = A11yNode::new(id, Role::Group, "Part", Rect::ZERO);
        Some(b.with_node(group, |b| self.build_inside(b)))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.kids.iter().map(|kid| kid as &dyn Widget).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.kids
            .iter_mut()
            .map(|kid| kid as &mut dyn Widget)
            .collect()
    }
}

fn records(root: &Part) -> Records {
    let mut id_map = NodeIdMap::new();
    let mut builder = A11yBuilder::new(&mut id_map, root.id());
    builder.build_root(root);
    builder.finish().records
}

fn ids<const N: usize>() -> [NodeId; N] {
    std::array::from_fn(|_| NodeId::next())
}

fn record(records: &Records, index: usize) -> &WidgetRecord {
    records.get(index).expect("the build recorded the widget")
}

#[test]
fn records_hold_each_widgets_own_nodes_and_the_node_it_was_placed_under() {
    let [root, group, leaf, leaf_node, bare, inner, inner_node] = ids();
    let tree = part(
        root,
        Some(group),
        vec![
            part(leaf, Some(leaf_node), Vec::new()),
            part(bare, None, vec![part(inner, Some(inner_node), Vec::new())]),
        ],
    );
    let records = records(&tree);
    let at = |index| record(&records, index);
    assert_eq!(
        (at(0).raw, at(0).own.clone(), at(0).anchor),
        (root, vec![group], None)
    );
    assert_eq!(at(0).kids, vec![Some(1), Some(2)]);
    assert_eq!(
        (at(1).own.clone(), at(1).anchor),
        (vec![leaf_node], Some(group))
    );
    assert_eq!(
        (at(2).raw, at(2).own.clone(), at(2).anchor),
        (bare, vec![], Some(group))
    );
    assert_eq!((at(3).parent, at(3).anchor), (Some(2), Some(group)));
    assert_eq!(at(3).own, vec![inner_node]);
}

#[test]
fn kids_follow_the_order_of_children_whatever_order_their_container_places_them() {
    let [root, first, second] = ids();
    let mut tree = part(
        root,
        None,
        vec![
            part(first, None, Vec::new()),
            part(second, None, Vec::new()),
        ],
    );
    tree.first = vec![1];
    let records = records(&tree);
    assert_eq!(record(&records, 0).kids, vec![Some(2), Some(1)]);
    assert_eq!(record(&records, 1).raw, second);
    assert_eq!(record(&records, 2).raw, first);
}

#[test]
fn node_mut_misses_a_childs_node_even_when_the_container_answers_the_childs_id() {
    let [shared, group, child_node] = ids();
    let mut tree = part(
        shared,
        Some(group),
        vec![part(shared, Some(child_node), Vec::new())],
    );
    tree.first = vec![0];
    tree.peek = Some(child_node);
    let _ = records(&tree);
    assert_eq!(
        tree.reached.get(),
        Some(false),
        "the container reached its child's node"
    );
    tree.peek = Some(group);
    let _ = records(&tree);
    assert_eq!(
        tree.reached.get(),
        Some(true),
        "the container lost its own node"
    );
}

#[test]
fn records_hold_each_widgets_focus_stops() {
    let [root, node, stop] = ids();
    let mut tree = part(root, Some(node), Vec::new());
    tree.stops = vec![node, stop];
    let records = records(&tree);
    assert_eq!(record(&records, 0).stops, vec![node, stop]);
}
