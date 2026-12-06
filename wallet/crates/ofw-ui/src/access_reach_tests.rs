//! Unit tests for the cost of the seal's reach.

use std::cell::Cell;

use crate::access::{A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, NodeIdMap, Role};
use crate::access_id::NodeId;
use crate::app_a11y::build_raw_snapshot;
use crate::event::{Event, Handled};
use crate::geometry::{Point, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

thread_local! {
    static INDEX_BUILDS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn count_index() {
    INDEX_BUILDS.with(|n| n.set(n.get() + 1));
}

/// `Leaf` publishes one node with `role` under its own id.
struct Leaf {
    id: NodeId,
    role: Role,
}

impl Widget for Leaf {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(10.0, 10.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = Rect::from_origin_size(Point::ZERO, Size::new(10.0, 10.0));
        Some(b.add_leaf(A11yNode::new(self.id, self.role, "Part", bounds)))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `index_builds` publishes a `Leaf` with `role` and counts the seal's node indexes.
fn index_builds(role: Role) -> usize {
    let leaf = Leaf {
        id: NodeId::next(),
        role,
    };
    INDEX_BUILDS.with(|n| n.set(0));
    let size = Size::new(10.0, 10.0);
    let _ = build_raw_snapshot(&leaf, &mut NodeIdMap::new(), "Test", size, 1);
    INDEX_BUILDS.with(Cell::get)
}

#[test]
fn a_secure_field_without_a_contest_is_indexed_once_for_the_seal() {
    assert_eq!(index_builds(Role::SecureTextField), 1);
}

#[test]
fn a_tree_without_a_secure_field_or_a_contest_builds_no_index_for_the_seal() {
    assert_eq!(index_builds(Role::Button), 0);
}
