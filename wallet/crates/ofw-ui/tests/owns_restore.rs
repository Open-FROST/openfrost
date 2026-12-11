//! These tests verify that a node keeps every `owns` entry it had during the build. A widget that
//! replaces the relations of its own nodes through `node_mut` leaves each owned echo sealed, and
//! `node_mut` misses a child's nodes, so a container can't replace theirs.

mod publisher_support;
mod script_support;
mod secret_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, App, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Relations, Role, Size, Theme, Widget,
};
use publisher_support::{node, plain, queue_secret, writes_clipboard, PART_SIZE, SECRET};
use script_support::{script, secret, secure, Script};
use secret_support::holds_secret;

/// `OWN` is why `node_mut` must return a node the widget built now published. A `None` there would
/// skip the edit and let the test pass without testing anything, so the test panics instead.
const OWN: &str = "node_mut returned the widget's own node";

/// `Typist` is a focusable secure field under `id` that owns an echo beside it. It echoes what the
/// user types into the echo's name and emits a text event for each edit.
struct Typist {
    id: NodeId,
    echo: NodeId,
    text: String,
}

/// `Relabel` places `inner` through `build_child`. Then it tries to label the child's first node
/// by replacing every relation through `node_mut`. `reached` tells whether `node_mut` returned it.
struct Relabel {
    id: NodeId,
    label: NodeId,
    inner: Box<dyn Widget>,
    reached: Rc<Cell<bool>>,
}

macro_rules! test_widget {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl Widget for Typist {
    test_widget!();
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
        let field = b.add_leaf(secure(self.id, &[self.echo], b));
        let echo = A11yNode::new(
            self.echo,
            Role::Text,
            self.text.clone(),
            b.bounds(PART_SIZE),
        );
        b.add_leaf(echo);
        Some(field)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Relabel {
    test_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let label = b.add_leaf(node(self.label, Role::Text, b));
        let field = b.build_child(self.inner.as_ref())?;
        if let Some(node) = b.node_mut(field) {
            self.reached.set(true);
            node.relations = Relations {
                labelled_by: vec![label],
                ..Relations::default()
            };
        }
        Some(field)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.inner.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.inner.as_mut()]
    }
}

fn relabel(inner: Box<dyn Widget>) -> Relabel {
    Relabel {
        id: NodeId::next(),
        label: NodeId::next(),
        inner,
        reached: Rc::new(Cell::new(false)),
    }
}

/// `mount` puts a quiet plain field before `widgets`, focuses it, and returns the app.
fn mount(widgets: Vec<Box<dyn Widget>>) -> App {
    let quiet = plain(false);
    let focus = quiet.id;
    let first = Column::new().push(quiet);
    let root = widgets.into_iter().fold(first, Column::push_boxed);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(focus)).0);
    app
}

fn assert_no_secret(app: &App) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    assert!(!holds_secret(&snap, SECRET), "the echo left the seal");
}

#[test]
fn node_mut_misses_a_childs_field_so_its_container_cannot_relabel_it() {
    let (id, echo) = (NodeId::next(), NodeId::next());
    let typist = Typist {
        id,
        echo,
        text: String::new(),
    };
    let relabel = relabel(Box::new(typist));
    let reached = relabel.reached.clone();
    let mut app = mount(vec![Box::new(relabel)]);
    assert!(!reached.get(), "node_mut reached the child's field");
    assert!(app.set_focus(Some(id)).0);
    let _ = app.handle(Event::Text(SECRET.into()));

    assert_no_secret(&app);
    let echoed = |ev: &A11yEvent| matches!(ev, A11yEvent::TextChanged { .. });
    let events = app.take_a11y_events();
    assert!(!events.iter().any(echoed), "the echo's text event stayed");
}

#[test]
fn a_field_that_replaces_its_own_relations_keeps_a_helpers_owned_echo_sealed() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let owner = script(move |b| {
        let id = b.add_leaf(secure(field, &[echo], b));
        b.node_mut(id).expect(OWN).relations = Relations::default();
        Some(id)
    });
    let owner_queue = owner.queued.clone();
    let helper = Script {
        id: echo,
        ..script(move |b| Some(b.add_leaf(secret(echo, b))))
    };
    let helper_queue = helper.queued.clone();
    let mut app = mount(vec![Box::new(owner), Box::new(helper)]);
    assert_no_secret(&app);

    queue_secret(&owner_queue);
    queue_secret(&helper_queue);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    let (_, fx) = app.deliver_to(echo, Event::MenuCommand(1));
    assert!(!writes_clipboard(&fx));
}

#[test]
fn a_widget_that_replaces_the_relations_of_its_node_below_a_field_keeps_the_owned_echo_sealed() {
    let (field, group, echo) = (NodeId::next(), NodeId::next(), NodeId::next());
    let owner = script(move |b| {
        let id = b.with_node(secure(field, &[], b), |b| {
            let mut inner = node(group, Role::Group, b);
            inner.relations.owns.push(echo);
            b.add_leaf(inner);
        });
        b.add_leaf(secret(echo, b));
        b.node_mut(group).expect(OWN).relations = Relations::default();
        Some(id)
    });
    let app = mount(vec![Box::new(owner)]);
    assert_no_secret(&app);
}

#[test]
fn owns_a_widget_adds_through_node_mut_stay_beside_the_restored_ones() {
    let (field, echo, extra) = (NodeId::next(), NodeId::next(), NodeId::next());
    let owner = script(move |b| {
        let id = b.add_leaf(secure(field, &[echo], b));
        b.add_leaf(secret(echo, b));
        b.add_leaf(node(extra, Role::Text, b));
        b.node_mut(id).expect(OWN).relations.owns = vec![extra];
        Some(id)
    });
    let app = mount(vec![Box::new(owner)]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(echo).is_none(), "the restored owns lost the echo");
    assert!(snap.node(extra).is_none(), "the added owns lost its node");
}

#[test]
fn owns_a_first_node_mut_adds_survive_a_second_that_replaces_the_relations() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let owner = script(move |b| {
        let id = b.add_leaf(secure(field, &[], b));
        let live = b.add_leaf(secret(echo, b));
        b.node_mut(id).expect(OWN).relations.owns.push(live);
        b.node_mut(id).expect(OWN).relations = Relations::default();
        Some(id)
    });
    let app = mount(vec![Box::new(owner)]);
    assert_no_secret(&app);
}
