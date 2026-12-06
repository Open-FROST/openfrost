//! These tests verify that each node in a build gets its own id. A node that reuses an id the build
//! already assigned gets a fresh one, so every view of the tree names the same node.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yNode, A11yResult, A11yValue, App, Column,
    Event, EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Role, Size, States, Theme,
    Widget,
};

const SECRET: &str = "hunter2";
const PART_SIZE: Size = Size::new(160.0, 32.0);

/// `Echoing` is a focusable secure field under its own id. It echoes what the user types into a
/// text node at `echo`. The echo sits below the field, or beside it and owned by it when `owned`
/// is set.
struct Echoing {
    id: NodeId,
    echo: NodeId,
    owned: bool,
    text: String,
}

/// `Copycat` publishes a node with `role` and `states` under `node`, an id another widget uses.
struct Copycat {
    id: NodeId,
    node: NodeId,
    role: Role,
    states: States,
}

macro_rules! leaf_widget {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
        fn children(&self) -> Vec<&dyn Widget> {
            Vec::new()
        }
        fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
            Vec::new()
        }
    };
}

impl Widget for Echoing {
    leaf_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::Text(typed) = ev else {
            return Handled::No;
        };
        self.text.push_str(typed);
        cx.emit_a11y(A11yEvent::TextChanged {
            id: self.echo,
            range: (0, 0),
            inserted: typed.clone(),
        });
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = A11yNode::new(
            self.id,
            Role::SecureTextField,
            "Password",
            b.bounds(PART_SIZE),
        );
        field.states = States::FOCUSABLE | States::EDITABLE;
        let echo = A11yNode::new(
            self.echo,
            Role::Text,
            self.text.clone(),
            b.bounds(PART_SIZE),
        );
        if !self.owned {
            return Some(b.with_node(field, |b| {
                b.add_leaf(echo);
            }));
        }
        field.relations.owns.push(self.echo);
        let id = b.add_leaf(field);
        b.add_leaf(echo);
        Some(id)
    }
}

impl Widget for Copycat {
    leaf_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.node, self.role, "Copy", b.bounds(PART_SIZE));
        node.states = self.states;
        Some(b.add_leaf(node))
    }
}

fn copycat(node: NodeId, role: Role, states: States) -> Copycat {
    Copycat {
        id: NodeId::next(),
        node,
        role,
        states,
    }
}

/// `assert_echo_sealed` types the secret into an `Echoing` field that a plain text node after it
/// copies the id of. The echo and its text event must still stay out of the published tree.
fn assert_echo_sealed(owned: bool) {
    let (id, echo) = (NodeId::next(), NodeId::next());
    let field = Echoing {
        id,
        echo,
        owned,
        text: String::new(),
    };
    let copy = copycat(id, Role::Text, States::EMPTY);
    let mut app = App::new(
        Box::new(Column::new().push(field).push(copy)),
        Theme::light(),
    );
    assert!(app.set_focus(Some(id)).0);
    let _ = app.handle(Event::Text(SECRET.into()));

    let snap = app.a11y_snapshot();
    assert!(snap.node(echo).is_none(), "the echo stayed in the tree");
    assert!(
        !format!("{snap:?}").contains(SECRET),
        "plaintext reached the snapshot"
    );
    let events = app.take_a11y_events();
    let echoed = |ev: &A11yEvent| matches!(ev, A11yEvent::TextChanged { .. });
    assert!(!events.iter().any(echoed), "the echo's text event stayed");
}

#[test]
fn plain_node_that_copies_a_secure_fields_id_leaves_its_echo_sealed() {
    assert_echo_sealed(false);
}

#[test]
fn plain_node_that_copies_a_secure_fields_id_leaves_what_it_owns_sealed() {
    assert_echo_sealed(true);
}

#[test]
fn secure_field_after_a_node_with_its_id_keeps_one_node_per_id() {
    let mut id_map = NodeIdMap::new();
    let taken = id_map.id_for_key(A11yKey::widget("pw"));
    let first = copycat(taken, Role::Group, States::FOCUSABLE);
    let field = copycat(
        taken,
        Role::SecureTextField,
        States::FOCUSABLE | States::EDITABLE,
    );
    let root = Column::new().push(first).push(field);
    let app = App::with_id_map(Box::new(root), Theme::light(), id_map);

    let snap = app.a11y_snapshot();
    snap.validate().expect("every node has its own id");
    assert_eq!(snap.nodes.iter().filter(|n| n.id == taken).count(), 1);
    assert_eq!(snap.node(taken).map(|n| n.role), Some(Role::Group));
    let secure = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::SecureTextField);
    assert_eq!(
        secure.count(),
        1,
        "the field stays published under a fresh id"
    );
}
