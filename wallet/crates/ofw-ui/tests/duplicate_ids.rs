//! These tests verify that each node in a build gets its own id. A node that reuses an id the build
//! already assigned gets a fresh one, so every view of the tree names the same node. A secure field
//! keeps a contested id over a plain node.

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
fn secure_field_after_a_plain_node_with_its_id_takes_the_id() {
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
    assert_eq!(
        snap.node(taken).map(|n| n.role),
        Some(Role::SecureTextField)
    );
    let plain = snap.nodes.iter().filter(|n| n.role == Role::Group);
    assert_eq!(
        plain.count(),
        1,
        "the plain node stays published under a fresh id"
    );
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

/// `assert_contest_settled` checks that the field holds `id` and seals its echo, and that the copy
/// holds a fresh id with its own child inside.
fn assert_contest_settled(app: &App, id: NodeId, echo: NodeId, inner: NodeId) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("every node has its own id");
    assert_eq!(snap.node(id).map(|n| n.role), Some(Role::SecureTextField));
    assert!(snap.node(echo).is_none(), "the echo left its field");
    let copy = snap
        .nodes
        .iter()
        .find(|n| n.name == "Copy")
        .expect("the copy");
    assert_ne!(copy.id, id);
    assert_eq!(copy.children, vec![inner]);
    assert_eq!(snap.node(inner).and_then(|n| n.parent), Some(copy.id));
}

#[test]
fn focus_on_a_secure_stop_after_a_plain_node_with_its_id_is_secure_focus() {
    let (mut app, id, echo, inner) = contest(true);
    assert!(app.set_focus(Some(id)).0);
    assert_contest_settled(&app, id, echo, inner);
    let snap = app.a11y_snapshot();
    let focused = snap.focus.and_then(|f| snap.node(f)).map(|n| n.role);
    assert_eq!(focused, Some(Role::SecureTextField));
}

#[test]
fn secure_field_before_a_plain_node_with_its_id_keeps_the_id() {
    let (app, id, echo, inner) = contest(false);
    assert_contest_settled(&app, id, echo, inner);
}

#[test]
fn node_turned_secure_through_node_mut_takes_the_contested_id() {
    let taken = NodeId::next();
    let first = copycat(taken, Role::Group, States::FOCUSABLE);
    let late = Copycat {
        late_role: Some(Role::SecureTextField),
        ..copycat(taken, Role::TextField, States::FOCUSABLE | States::EDITABLE)
    };
    let root = Column::new().push(first).push(late);
    let app = App::new(Box::new(root), Theme::light());
    let role = app.a11y_snapshot().node(taken).map(|n| n.role);
    assert_eq!(role, Some(Role::SecureTextField));
}
