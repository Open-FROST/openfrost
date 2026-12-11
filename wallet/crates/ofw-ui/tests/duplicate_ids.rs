//! These tests verify that a node which reuses an id the build already assigned locks the window.
//! The build stays a valid tree, but no node of it is published, so no view of the tree can take
//! one node for another. A secure field's echo therefore never reaches the snapshot.

mod lock_support;
mod publisher_support;
mod secret_support;

use lock_support::assert_locked;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, App, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

use publisher_support::{PART_SIZE, SECRET};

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
        cx.emit_a11y(
            self,
            A11yEvent::TextChanged {
                id: self.echo,
                range: (0, 0),
                inserted: typed.clone(),
            },
        );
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
/// text node after it that copies the field's id. The window locks, so the field's stop takes no
/// focus.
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
    assert_locked(&app);
    assert!(app.a11y_snapshot().node(echo).is_none(), "the echo stayed");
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

/// `shared_id` publishes an `Echoing` secure field under its own id and a plain `Copycat` group
/// with a child under the same id, the plain group first when `plain_first` is set. It returns
/// the field's id, the echo's id and the copy's child id.
fn shared_id(plain_first: bool) -> (App, NodeId, NodeId, NodeId) {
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

/// `assert_shared_id_locked` checks that the window locks with neither the field nor the copy
/// published, and that the field's stop takes no focus.
fn assert_shared_id_locked(plain_first: bool) {
    let (mut app, id, echo, inner) = shared_id(plain_first);
    assert_locked(&app);
    let snap = app.a11y_snapshot();
    for gone in [id, echo, inner] {
        assert!(snap.node(gone).is_none(), "{gone:?} stayed published");
    }
    assert!(!app.set_focus(Some(id)).0, "the field's stop took focus");
}

#[test]
fn secure_field_after_a_plain_node_with_its_id_locks_the_window() {
    assert_shared_id_locked(true);
}

#[test]
fn secure_field_before_a_plain_node_with_its_id_locks_the_window() {
    assert_shared_id_locked(false);
}

#[test]
fn node_turned_secure_through_node_mut_beside_a_copy_of_its_id_locks_the_window() {
    let taken = NodeId::next();
    let first = copycat(taken, Role::Group, States::FOCUSABLE);
    let late = Copycat {
        late_role: Some(Role::SecureTextField),
        ..copycat(taken, Role::TextField, States::FOCUSABLE | States::EDITABLE)
    };
    let root = Column::new().push(first).push(late);
    let app = App::new(Box::new(root), Theme::light());
    assert_locked(&app);
}
