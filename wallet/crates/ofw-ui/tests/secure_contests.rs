//! These tests verify that a contest over an id seals every node in it when the contest touches a
//! secure field. A relation names a node by its id, so it can't tell the nodes in a contest apart.
//! No node in such a contest stays published, and every widget that published one stays secure.

mod publisher_support;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};
use publisher_support::{node, queue_secret, shared, writes_clipboard, Shared, PART_SIZE, SECRET};
use table_support::{sample_columns, SharedTable, TestModel, VIEWPORT};

type Build = Box<dyn Fn(&mut A11yBuilder) -> Option<NodeId>>;

/// `Script` publishes what `build` adds and declares `stops` as its focus stops. It writes
/// `SECRET` on every event it gets and drains its queue.
struct Script {
    id: NodeId,
    stops: Vec<NodeId>,
    queued: Shared<Vec<AppEffect>>,
    build: Build,
}

fn script(build: impl Fn(&mut A11yBuilder) -> Option<NodeId> + 'static) -> Script {
    Script {
        id: NodeId::next(),
        stops: Vec::new(),
        queued: shared(Vec::new()),
        build: Box::new(build),
    }
}

impl Widget for Script {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        (self.build)(b)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `secure` builds a focusable secure field node under `id` that owns `owns`.
fn secure(id: NodeId, owns: &[NodeId], b: &A11yBuilder) -> A11yNode {
    let mut field = node(id, Role::SecureTextField, b);
    field.states = States::FOCUSABLE | States::EDITABLE;
    field.relations.owns.extend(owns);
    field
}

/// `secret` builds a text node under `id` that echoes what the user typed.
fn secret(id: NodeId, b: &A11yBuilder) -> A11yNode {
    A11yNode::new(id, Role::Text, SECRET, b.bounds(PART_SIZE))
}

/// `mount` puts `scripts` in a column and returns the app with each script's queue.
fn mount(scripts: Vec<Script>) -> (App, Vec<Shared<Vec<AppEffect>>>) {
    let queues = scripts.iter().map(|s| s.queued.clone()).collect();
    let root = scripts.into_iter().fold(Column::new(), Column::push);
    (App::new(Box::new(root), Theme::light()), queues)
}

/// `assert_sealed` checks that the tree is valid and holds no secret, and that each script's
/// queued write drops.
fn assert_sealed(app: &mut App, queues: &[Shared<Vec<AppEffect>>]) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    let published = format!("{snap:?}");
    assert!(!published.contains(SECRET), "the secret stayed published");
    for queued in queues {
        queue_secret(queued);
    }
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn second_field_on_an_id_a_field_owns_leaves_no_secret_published() {
    let (field, owned) = (NodeId::next(), NodeId::next());
    let owner = script(move |b| Some(b.add_leaf(secure(field, &[owned], b))));
    let helper = script(move |b| Some(b.add_leaf(secret(owned, b))));
    let second = script(move |b| Some(b.add_leaf(secure(owned, &[], b))));
    let (mut app, queues) = mount(vec![owner, helper, second]);
    assert!(app.a11y_snapshot().node(owned).is_none());
    assert_sealed(&mut app, &queues);
}

#[test]
fn plain_node_before_an_owned_echo_on_its_id_leaves_no_secret_published() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Group, b))));
    let echoing = script(move |b| {
        let id = b.add_leaf(secure(field, &[echo], b));
        b.add_leaf(secret(echo, b));
        Some(id)
    });
    let (mut app, queues) = mount(vec![copy, echoing]);
    assert!(app.a11y_snapshot().node(echo).is_none());
    assert_sealed(&mut app, &queues);
}

#[test]
fn owned_echo_a_helper_publishes_after_a_plain_node_on_its_id_stays_sealed() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Text, b))));
    let owner = script(move |b| Some(b.add_leaf(secure(field, &[echo], b))));
    let helper = script(move |b| Some(b.add_leaf(secret(echo, b))));
    let (mut app, queues) = mount(vec![copy, owner, helper]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn plain_node_on_an_id_a_node_inside_a_field_owns_leaves_no_secret_published() {
    let (field, group, echo) = (NodeId::next(), NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Group, b))));
    let echoing = script(move |b| {
        let id = b.with_node(secure(field, &[], b), |b| {
            let mut inner = node(group, Role::Group, b);
            inner.relations.owns.push(echo);
            b.add_leaf(inner);
        });
        b.add_leaf(secret(echo, b));
        Some(id)
    });
    let (mut app, queues) = mount(vec![copy, echoing]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn echo_on_the_id_of_a_fields_ancestor_it_owns_stays_sealed() {
    let (holder, field) = (NodeId::next(), NodeId::next());
    let host = script(move |b| {
        Some(b.with_node(node(holder, Role::Group, b), |b| {
            b.add_leaf(secure(field, &[holder], b));
            b.add_leaf(secret(holder, b));
        }))
    });
    let (mut app, queues) = mount(vec![host]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn contest_a_sealed_contest_owns_is_sealed_too() {
    let (group, echo) = (NodeId::next(), NodeId::next());
    let copy = script(move |b| Some(b.add_leaf(node(echo, Role::Text, b))));
    let echoing = script(move |b| {
        let mut owner = node(group, Role::Group, b);
        owner.relations.owns.push(echo);
        b.add_leaf(owner);
        let field = b.add_leaf(secure(group, &[], b));
        b.add_leaf(secret(echo, b));
        Some(field)
    });
    let (mut app, queues) = mount(vec![copy, echoing]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn second_field_on_an_owned_echos_live_id_leaves_no_secret_published() {
    let (field, echo) = (NodeId::next(), NodeId::next());
    let echoing = script(move |b| {
        let id = b.add_leaf(secure(field, &[], b));
        let live = b.add_leaf(secret(echo, b));
        b.node_mut(id)?.relations.owns.push(live);
        Some(id)
    });
    let copy = script(move |b| Some(b.add_leaf(secure(echo, &[], b))));
    let (mut app, queues) = mount(vec![echoing, copy]);
    assert_sealed(&mut app, &queues);
}

#[test]
fn modal_popup_on_a_background_buttons_id_lets_no_background_node_escape() {
    let (taken, dialog) = (NodeId::next(), NodeId::next());
    let button = script(move |b| {
        let mut button = node(taken, Role::Button, b);
        button.states = States::FOCUSABLE;
        Some(b.add_leaf(button))
    });
    let host = script(move |b| {
        let popup = b.add_leaf(secure(taken, &[], b));
        let mut modal = node(dialog, Role::Dialog, b);
        modal.states = States::MODAL;
        modal.relations.owns.push(popup);
        Some(b.add_leaf(modal))
    });
    let (mut app, queues) = mount(vec![button, host]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(taken).is_none());
    let outside = snap.nodes.iter().filter(|n| n.id != dialog);
    for n in outside.filter(|n| n.role != Role::Window) {
        assert!(
            n.states.contains(States::INACCESSIBLE),
            "{:?} escaped",
            n.id
        );
    }
    assert!(!app.set_focus(Some(taken)).0);
    assert_sealed(&mut app, &queues);
}

#[test]
fn chained_contests_over_a_table_header_leave_none_of_their_nodes_published() {
    let model = TestModel::generated(3, Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Rc::new(RefCell::new(Table::new(sample_columns(), Box::new(model))));
    let header = Rc::new(Cell::new(None));
    let target = header.clone();
    let pair = script(move |b| {
        let first = b.add_leaf(secure(target.get()?, &[], b));
        b.add_leaf(secure(first, &[], b));
        Some(first)
    });
    let queues = vec![pair.queued.clone()];
    let root = Column::new()
        .push_flex(1.0, SharedTable(table.clone()))
        .push(pair);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(VIEWPORT, 1.0);
    let id = table.borrow().focus_stops()[0];
    header.set(Some(id));
    let _ = app.update_root(|_, _| ());

    let snap = app.a11y_snapshot();
    assert!(snap.node(id).is_none(), "the header row stayed");
    let fields = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::SecureTextField);
    assert_eq!(fields.count(), 0, "a contested field stayed");
    assert_sealed(&mut app, &queues);
}

#[test]
fn secure_field_on_the_window_roots_id_leaves_the_root_in_place() {
    let window = NodeId::next();
    let host = script(move |b| {
        let root = A11yNode::new(window, Role::Window, "Window", b.bounds(PART_SIZE));
        Some(b.with_node(root, |b| {
            b.add_leaf(secure(window, &[], b));
        }))
    });
    let (mut app, queues) = mount(vec![host]);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.root, window);
    assert!(!snap.nodes.iter().any(|n| n.role == Role::SecureTextField));
    assert_sealed(&mut app, &queues);
}

#[test]
fn secure_stop_after_a_plain_node_with_its_id_takes_no_focus() {
    let taken = NodeId::next();
    let copy = script(move |b| Some(b.add_leaf(node(taken, Role::Group, b))));
    let owner = Script {
        id: taken,
        stops: vec![taken],
        ..script(move |b| Some(b.add_leaf(secure(taken, &[], b))))
    };
    let (mut app, queues) = mount(vec![copy, owner]);
    let snap = app.a11y_snapshot();
    assert!(snap.node(taken).is_none());
    assert!(
        !snap.nodes.iter().any(|n| n.name == "Part"),
        "a node stayed"
    );
    assert!(!app.set_focus(Some(taken)).0);
    assert_sealed(&mut app, &queues);
}
