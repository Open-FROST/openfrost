//! These tests verify that a widget's place against an open modal follows the nodes it published.
//! A widget without a node takes the place of the node it was placed under. A widget with nodes
//! both inside and outside the modal routes pointer events but takes no keys.

mod place_support;
mod publisher_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};
use place_support::{ear, Ear, Heard};
use publisher_support::{node, PART_SIZE};

/// `Host` publishes a modal dialog under its own id. With `inner` set, it also publishes the
/// focusable button `inner` inside the dialog and the plain node `outer` outside it. It places its
/// pane beside the dialog, outside the modal node. It records each event it gets and hands
/// pointer events to the pane.
struct Host {
    id: NodeId,
    inner: Option<(NodeId, NodeId)>,
    pane: Ear,
    heard: Heard,
}

impl Host {
    fn build_dialog(&self, b: &mut A11yBuilder) -> NodeId {
        let mut dialog = node(self.id, Role::Dialog, b);
        dialog.states = States::MODAL;
        let Some((inner, outer)) = self.inner else {
            return b.add_leaf(dialog);
        };
        let id = b.with_node(dialog, |b| {
            let mut button = node(inner, Role::Button, b);
            button.states = States::FOCUSABLE;
            let _ = b.add_leaf(button);
        });
        let _ = b.add_leaf(node(outer, Role::Text, b));
        id
    }
}

impl Widget for Host {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        let rect = Rect::new(0.0, 0.0, PART_SIZE.w, PART_SIZE.h);
        let _ = cx.dispatch_child(rect, &mut self.pane, ev);
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.inner.map(|(inner, _)| inner).into_iter().collect()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let id = self.build_dialog(b);
        let _ = b.build_child(&self.pane);
        Some(id)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.pane]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.pane]
    }
}

fn host(inner: Option<(NodeId, NodeId)>) -> (Host, Heard, Heard) {
    let pane = ear(None);
    let pane_heard = pane.heard.clone();
    let heard = Heard::default();
    let host = Host {
        id: NodeId::next(),
        inner,
        pane,
        heard: heard.clone(),
    };
    (host, heard, pane_heard)
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn press() -> Event {
    Event::MouseDown {
        at: Point::new(4.0, 4.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

#[test]
fn background_pane_without_a_node_beside_a_modal_gets_no_keys_or_clicks() {
    let (host, _, pane) = host(None);
    let dialog = host.id;
    let mut app = App::new(Box::new(host), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    for ev in [
        press(),
        key(Key::Escape),
        key(Key::Char('b')),
        Event::Text("b".into()),
    ] {
        let _ = app.handle(ev);
    }
    let _ = app.deliver_to(dialog, Event::MenuCommand(1));
    assert!(
        pane.borrow().is_empty(),
        "the pane heard {:?}",
        pane.borrow()
    );
}

#[test]
fn widget_with_nodes_inside_and_outside_a_modal_routes_clicks_but_takes_no_keys() {
    let inner = NodeId::next();
    let (host, heard, _) = host(Some((inner, NodeId::next())));
    let mut app = App::new(Box::new(host), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert!(
        !app.set_focus(Some(inner)).0,
        "a stop of a widget across the modal took focus"
    );
    let _ = app.handle(key(Key::Char('b')));
    let _ = app.deliver_to(inner, Event::MenuCommand(1));
    assert!(
        heard.borrow().is_empty(),
        "the host took {:?}",
        heard.borrow()
    );
    let _ = app.handle(press());
    assert_eq!(heard.borrow().len(), 1, "the click missed the host");
}
