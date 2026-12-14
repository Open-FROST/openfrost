//! These tests verify that a widget's focus stops count only while the widget's top node, the
//! first node it publishes, is enabled and accessible. A widget whose stops are its own nodes
//! takes focus on them, and one that publishes its stops under a disabled or inaccessible group
//! gets no focus.

mod common;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::TestButton;
use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Dialog, Event, EventCx,
    Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};
use table_support::{key_press, make_app, sample_columns, table_of, TestModel, VIEWPORT};

const STOP_SIZE: Size = Size::new(80.0, 32.0);

/// `Stops` publishes focusable stops, inside a node under its own id when `own` is true. That
/// node carries `own_states`.
struct Stops {
    id: NodeId,
    stops: Vec<NodeId>,
    own: bool,
    own_states: States,
}

/// `OwningModal` publishes a modal dialog that owns `owned`, a node another widget publishes.
struct OwningModal {
    id: NodeId,
    owned: NodeId,
}

fn stop_node(id: NodeId, role: Role, b: &A11yBuilder) -> A11yNode {
    let mut node = A11yNode::new(id, role, "Stop", b.bounds(STOP_SIZE));
    node.states = States::FOCUSABLE;
    node
}

impl Stops {
    fn add_stops(&self, b: &mut A11yBuilder) {
        for &stop in &self.stops {
            let _ = b.add_leaf(stop_node(stop, Role::Button, b));
        }
    }
}

impl Widget for Stops {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        STOP_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !self.own {
            self.add_stops(b);
            return None;
        }
        let mut group = A11yNode::new(self.id, Role::Group, "Stops", b.bounds(STOP_SIZE));
        group.states = self.own_states;
        Some(b.with_node(group, |b| self.add_stops(b)))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for OwningModal {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        STOP_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Dialog, "Modal", b.bounds(STOP_SIZE));
        node.states = States::MODAL;
        node.relations.owns = vec![self.owned];
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn tab(app: &mut App) {
    let _ = app.handle(key_press(Key::Tab, Mods::NONE));
}

#[test]
fn stops_a_widget_publishes_without_a_group_take_focus() {
    let stops = vec![NodeId::next(), NodeId::next()];
    let only = Stops {
        id: NodeId::next(),
        stops: stops.clone(),
        own: false,
        own_states: States::EMPTY,
    };
    let btn_id = NodeId::next();
    let presses = Rc::new(RefCell::new(0));
    let btn = TestButton::new(btn_id, "Plain", STOP_SIZE, presses);
    let mut app = App::new(Box::new(Column::new().push(btn).push(only)), Theme::light());
    for expected in [btn_id, stops[0], stops[1], btn_id] {
        tab(&mut app);
        assert_eq!(app.focus(), Some(expected));
    }
}

#[test]
fn stops_of_a_widget_whose_own_node_is_disabled_or_inaccessible_take_no_focus() {
    for blocked in [States::DISABLED, States::INACCESSIBLE] {
        let stop = NodeId::next();
        let owner = Stops {
            id: NodeId::next(),
            stops: vec![stop],
            own: true,
            own_states: blocked,
        };
        let btn_id = NodeId::next();
        let btn = TestButton::new(btn_id, "Plain", STOP_SIZE, Rc::new(RefCell::new(0)));
        let mut app = App::new(
            Box::new(Column::new().push(btn).push(owner)),
            Theme::light(),
        );
        assert!(!app.set_focus(Some(stop)).0);
        for _ in 0..3 {
            tab(&mut app);
            assert_eq!(app.focus(), Some(btn_id));
        }
    }
}

#[test]
fn table_still_offers_its_header_and_body_stops() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(5, calls, sorts);
    let mut app = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
    let body = table_of(&app).id();
    tab(&mut app);
    let header = app.focus().expect("the header stop takes focus first");
    assert_ne!(header, body);
    tab(&mut app);
    assert_eq!(app.focus(), Some(body));
}

#[test]
fn stop_owned_by_a_modal_counts_only_when_its_widget_sits_inside() {
    let stop = NodeId::next();
    let outside = Stops {
        id: NodeId::next(),
        stops: vec![stop],
        own: true,
        own_states: States::EMPTY,
    };
    let modal = OwningModal {
        id: NodeId::next(),
        owned: stop,
    };
    let mut app = App::new(
        Box::new(Column::new().push(outside).push(modal)),
        Theme::light(),
    );
    assert!(!app.set_focus(Some(stop)).0);
    tab(&mut app);
    assert_eq!(app.focus(), None);
}

#[test]
fn dialog_heading_takes_focus_when_only_a_blocked_owner_declares_stops() {
    for blocked in [States::DISABLED, States::INACCESSIBLE] {
        let (heading, stop) = (NodeId::next(), NodeId::next());
        let owner = Stops {
            id: NodeId::next(),
            stops: vec![stop],
            own: true,
            own_states: blocked,
        };
        let mut dlg = Dialog::new(Column::new(), owner)
            .heading_id(heading)
            .title("Blocked");
        let _ = dlg.open_from(None);
        let app = App::new(Box::new(dlg), Theme::light());
        let snap = app.a11y_snapshot();
        let focusable = snap
            .node(heading)
            .unwrap()
            .states
            .contains(States::FOCUSABLE);
        assert!(
            focusable,
            "{blocked:?}: the heading stayed out of the focus order"
        );
        assert_eq!(app.focus(), Some(heading), "{blocked:?}");
    }
}

/// `Outer` wraps a dialog and also declares `stop`, a node inside the dialog's content.
struct Outer {
    id: NodeId,
    stop: NodeId,
    dialog: Dialog,
}

impl Widget for Outer {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.dialog.layout(cx, max)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.stop]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.dialog)
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.dialog]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.dialog]
    }
}

#[test]
fn dialog_heading_takes_focus_when_a_widget_outside_the_dialog_declares_its_stop() {
    let (heading, stop) = (NodeId::next(), NodeId::next());
    let inner = Stops {
        id: NodeId::next(),
        stops: vec![stop],
        own: false,
        own_states: States::EMPTY,
    };
    let mut dialog = Dialog::new(Column::new(), inner)
        .heading_id(heading)
        .title("Outer");
    let _ = dialog.open_from(None);
    let outer = Outer {
        id: NodeId::next(),
        stop,
        dialog,
    };
    let app = App::new(Box::new(outer), Theme::light());
    assert!(!app.is_locked());
    let heading_node = app.a11y_snapshot().node(heading).cloned().unwrap();
    assert!(heading_node.states.contains(States::FOCUSABLE));
    assert_eq!(app.focus(), Some(heading));
}
