//! These tests verify that a node keeps every `owns` entry it had during the build. A container
//! that builds a child by a direct call shares the child's publisher, so `node_mut` reaches the
//! child's nodes. Replacing their relations still leaves each owned echo sealed.

mod publisher_support;
mod script_support;
mod secret_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, App, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Relations, Role, Size, Theme, Widget,
};
use publisher_support::{node, plain, queue_secret, writes_clipboard, PART_SIZE, SECRET};
use script_support::{script, secret, secure, Script};
use secret_support::holds_secret;

/// `Typist` is a focusable secure field under `id` that owns an echo beside it. It echoes what the
/// user types into the echo's name and emits a text event for each edit.
struct Typist {
    id: NodeId,
    echo: NodeId,
    text: String,
}

/// `Relabel` builds `inner` by a direct call, so it publishes the child's nodes itself. Then it
/// labels `target`, or the child's first node, by replacing every relation through `node_mut`.
struct Relabel {
    id: NodeId,
    label: NodeId,
    target: Option<NodeId>,
    inner: Box<dyn Widget>,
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
        cx.emit_a11y(A11yEvent::TextChanged {
            id: self.echo,
            range: (0, 0),
            inserted: typed.clone(),
        });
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
        let field = self.inner.build_a11y(b)?;
        if let Some(node) = b.node_mut(self.target.unwrap_or(field)) {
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

fn relabel(target: Option<NodeId>, inner: Box<dyn Widget>) -> Relabel {
    Relabel {
        id: NodeId::next(),
        label: NodeId::next(),
        target,
        inner,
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
fn container_that_relabels_a_field_it_builds_directly_keeps_the_owned_echo_sealed() {
    let (id, echo) = (NodeId::next(), NodeId::next());
    let typist = Typist {
        id,
        echo,
        text: String::new(),
    };
    let mut app = mount(vec![Box::new(relabel(None, Box::new(typist)))]);
    assert!(app.set_focus(Some(id)).0);
    let _ = app.handle(Event::Text(SECRET.into()));

    assert_no_secret(&app);
    let echoed = |ev: &A11yEvent| matches!(ev, A11yEvent::TextChanged { .. });
    let events = app.take_a11y_events();
    assert!(!events.iter().any(echoed), "the echo's text event stayed");
}

#[test]
fn container_that_relabels_a_field_keeps_a_helpers_owned_echo_sealed() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let owner = script(move |b| Some(b.add_leaf(secure(field, &[echo], b))));
    let owner_queue = owner.queued.clone();
    let helper = Script {
        id: echo,
        ..script(move |b| Some(b.add_leaf(secret(echo, b))))
    };
    let helper_queue = helper.queued.clone();
    let mut app = mount(vec![
        Box::new(relabel(None, Box::new(owner))),
        Box::new(helper),
    ]);
    assert_no_secret(&app);

    queue_secret(&owner_queue);
    queue_secret(&helper_queue);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
    let (_, fx) = app.deliver_to(echo, Event::MenuCommand(1));
    assert!(!writes_clipboard(&fx));
}

#[test]
fn container_that_relabels_a_node_below_a_field_keeps_the_owned_echo_sealed() {
    let (field, group, echo) = (NodeId::next(), NodeId::next(), NodeId::next());
    let owner = script(move |b| {
        let id = b.with_node(secure(field, &[], b), |b| {
            let mut inner = node(group, Role::Group, b);
            inner.relations.owns.push(echo);
            b.add_leaf(inner);
        });
        b.add_leaf(secret(echo, b));
        Some(id)
    });
    let app = mount(vec![Box::new(relabel(Some(group), Box::new(owner)))]);
    assert_no_secret(&app);
}

#[test]
fn owns_a_container_adds_through_node_mut_stay_beside_the_restored_ones() {
    let (field, echo, extra) = (NodeId::next(), NodeId::next(), NodeId::next());
    let owner = script(move |b| {
        let id = b.add_leaf(secure(field, &[echo], b));
        b.add_leaf(secret(echo, b));
        b.add_leaf(node(extra, Role::Text, b));
        b.node_mut(id)?.relations.owns = vec![extra];
        Some(id)
    });
    let app = mount(vec![Box::new(owner)]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(echo).is_none(), "the restored owns lost the echo");
    assert!(snap.node(extra).is_none(), "the added owns lost its node");
}

#[test]
fn owns_a_child_adds_through_node_mut_stay_when_its_container_relabels_it() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let owner = script(move |b| {
        let id = b.add_leaf(secure(field, &[], b));
        let live = b.add_leaf(secret(echo, b));
        b.node_mut(id)?.relations.owns.push(live);
        Some(id)
    });
    let app = mount(vec![Box::new(relabel(None, Box::new(owner)))]);
    assert_no_secret(&app);
}
