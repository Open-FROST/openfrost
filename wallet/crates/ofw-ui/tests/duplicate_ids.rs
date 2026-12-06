//! These tests verify that each node in a build gets its own id. A node that reuses an id the build
//! already assigned gets a fresh one, so every view of the tree names the same node. When a secure
//! field takes part in the contest, every node in it leaves the tree.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, App, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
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

/// `Copycat` publishes a node named "Copy" with `role` and `states` under `node`, an id another
/// widget uses. With `child` set, a text node under that id sits inside it. With `late_role` set,
/// it then gives its node that role through `node_mut`.
struct Copycat {
    id: NodeId,
    node: NodeId,
    role: Role,
    states: States,
    child: Option<NodeId>,
    late_role: Option<Role>,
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
        let child = self
            .child
            .map(|id| A11yNode::new(id, Role::Text, "Inner", b.bounds(PART_SIZE)));
        let id = b.with_node(node, |b| {
            if let Some(child) = child {
                b.add_leaf(child);
            }
        });
        if let Some(role) = self.late_role {
            b.node_mut(id).expect("its own node").role = role;
        }
        Some(id)
    }
}

fn copycat(node: NodeId, role: Role, states: States) -> Copycat {
    Copycat {
        id: NodeId::next(),
        node,
        role,
        states,
        child: None,
        late_role: None,
    }
}

/// `assert_echo_sealed` publishes an `Echoing` field that already echoes the secret, and a plain
/// text node after it that copies the field's id. Neither the field nor its echo stays in the
/// published tree, so the field's stop takes no focus.
fn assert_echo_sealed(owned: bool) {
    let (id, echo) = (NodeId::next(), NodeId::next());
    let field = Echoing {
        id,
        echo,
        owned,
        text: SECRET.into(),
    };
    let copy = copycat(id, Role::Text, States::EMPTY);
    let root = Column::new().push(field).push(copy);
    let mut app = App::new(Box::new(root), Theme::light());

    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    assert!(snap.node(echo).is_none(), "the echo stayed in the tree");
    let published = format!("{snap:?}");
    assert!(
        !published.contains(SECRET),
        "plaintext reached the snapshot"
    );
    assert!(!app.set_focus(Some(id)).0, "the field's stop took focus");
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
fn plain_nodes_that_share_an_id_both_stay_published() {
    let taken = NodeId::next();
    let first = copycat(taken, Role::Group, States::FOCUSABLE);
    let second = copycat(taken, Role::Button, States::FOCUSABLE);
    let root = Column::new().push(first).push(second);
    let app = App::new(Box::new(root), Theme::light());

    let snap = app.a11y_snapshot();
    snap.validate().expect("every node has its own id");
    assert_eq!(snap.node(taken).map(|n| n.role), Some(Role::Group));
    let copies = snap.nodes.iter().filter(|n| n.name == "Copy");
    assert_eq!(copies.count(), 2, "the later node stays under a fresh id");
}

/// `contest` publishes an `Echoing` secure field under its own id and a plain `Copycat` group with
/// a child under the same id, the plain group first when `plain_first` is set. It returns the
/// field's id, the echo's id and the copy's child id.
fn contest(plain_first: bool) -> (App, NodeId, NodeId, NodeId) {
    let (id, echo, inner) = (NodeId::next(), NodeId::next(), NodeId::next());
    let field = Echoing {
        id,
        echo,
        owned: false,
        text: String::new(),
    };
    let copy = Copycat {
        child: Some(inner),
        ..copycat(id, Role::Group, States::FOCUSABLE)
    };
    let root = match plain_first {
        true => Column::new().push(copy).push(field),
        false => Column::new().push(field).push(copy),
    };
    let app = App::new(Box::new(root), Theme::light());
    (app, id, echo, inner)
}

/// `assert_contest_sealed` checks that neither the field nor the copy stays published, nor any
/// node below them, and that the field's stop takes no focus.
fn assert_contest_sealed(plain_first: bool) {
    let (mut app, id, echo, inner) = contest(plain_first);
    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    for gone in [id, echo, inner] {
        assert!(snap.node(gone).is_none(), "{gone:?} stayed published");
    }
    assert!(
        !snap.nodes.iter().any(|n| n.name == "Copy"),
        "the copy stayed"
    );
    assert!(!app.set_focus(Some(id)).0, "the field's stop took focus");
}

#[test]
fn secure_field_after_a_plain_node_with_its_id_leaves_the_tree_with_it() {
    assert_contest_sealed(true);
}

#[test]
fn secure_field_before_a_plain_node_with_its_id_leaves_the_tree_with_it() {
    assert_contest_sealed(false);
}

#[test]
fn node_turned_secure_through_node_mut_seals_its_contest() {
    let taken = NodeId::next();
    let first = copycat(taken, Role::Group, States::FOCUSABLE);
    let late = Copycat {
        late_role: Some(Role::SecureTextField),
        ..copycat(taken, Role::TextField, States::FOCUSABLE | States::EDITABLE)
    };
    let root = Column::new().push(first).push(late);
    let app = App::new(Box::new(root), Theme::light());
    let snap = app.a11y_snapshot();
    assert!(snap.node(taken).is_none());
    assert!(
        !snap.nodes.iter().any(|n| n.name == "Copy"),
        "a copy stayed"
    );
}
