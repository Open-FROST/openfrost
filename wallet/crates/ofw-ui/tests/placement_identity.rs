//! These tests verify that `build_child` tells a child apart by its address and its id together.
//! Zero-sized siblings share an address, and a wrapper shares one with its first field.

mod publisher_support;

use std::sync::OnceLock;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, LayoutCx, NodeId,
    PaintCx, Role, Size, Theme, Widget,
};
use publisher_support::{node, PART_SIZE};

/// These ids belong to the zero-sized widgets, one per kind.
static ZST_IDS: [OnceLock<NodeId>; 2] = [OnceLock::new(), OnceLock::new()];

/// `Zst` is a zero-sized widget of kind `N` that publishes a button under its id.
struct Zst<const N: usize>;

/// `Leaf` publishes a button under its id.
struct Leaf {
    id: NodeId,
}

/// `Wrapper` holds a leaf at its first byte and lists it as its one child.
#[repr(C)]
struct Wrapper {
    inner: Leaf,
    id: NodeId,
}

/// `Pair` lists two children and places only the second itself.
struct Pair {
    id: NodeId,
    kids: Vec<Box<dyn Widget>>,
}

/// `Host` lists its wrapper and places the wrapper's inner leaf instead.
struct Host {
    id: NodeId,
    wrapper: Wrapper,
}

/// `widget_body` implements the parts of [`Widget`] that every widget here shares.
macro_rules! widget_body {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
            Handled::No
        }
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl<const N: usize> Widget for Zst<N> {
    fn id(&self) -> NodeId {
        *ZST_IDS[N].get_or_init(NodeId::next)
    }
    widget_body!();
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.add_leaf(node(self.id(), Role::Button, b)))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Leaf {
    fn id(&self) -> NodeId {
        self.id
    }
    widget_body!();
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.add_leaf(node(self.id, Role::Button, b)))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Wrapper {
    fn id(&self) -> NodeId {
        self.id
    }
    widget_body!();
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.inner]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.inner]
    }
}

impl Widget for Pair {
    fn id(&self) -> NodeId {
        self.id
    }
    widget_body!();
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(self.kids[1].as_ref())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.kids.iter().map(|kid| kid.as_ref()).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.kids
            .iter_mut()
            .map(|kid| kid.as_mut() as &mut dyn Widget)
            .collect()
    }
}

impl Widget for Host {
    fn id(&self) -> NodeId {
        self.id
    }
    widget_body!();
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.wrapper.inner)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.wrapper]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.wrapper]
    }
}

#[test]
fn zero_sized_siblings_each_build_once() {
    let kids: Vec<Box<dyn Widget>> = vec![Box::new(Zst::<0>), Box::new(Zst::<1>)];
    let ids = [Zst::<0>.id(), Zst::<1>.id()];
    let pair = Pair {
        id: NodeId::next(),
        kids,
    };
    let app = App::new(Box::new(pair), Theme::light());
    assert!(!app.is_locked(), "a zero-sized sibling built twice");
    let snap = app.a11y_snapshot();
    assert!(
        ids.iter().all(|&id| snap.node(id).is_some()),
        "a sibling never built"
    );
}

#[test]
fn placing_the_first_field_of_a_listed_wrapper_locks_the_window() {
    let wrapper = Wrapper {
        inner: Leaf { id: NodeId::next() },
        id: NodeId::next(),
    };
    let host = Host {
        id: NodeId::next(),
        wrapper,
    };
    let app = App::new(Box::new(host), Theme::light());
    assert!(app.is_locked(), "a grandchild took its parent's place");
}
