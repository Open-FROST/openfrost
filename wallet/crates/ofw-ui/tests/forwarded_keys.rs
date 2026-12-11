//! These tests verify that a container that forwards a key to a child through `dispatch_child`
//! hands the key only to a child that takes keys. A child sealed below a secure field, and a child
//! with nodes both inside and outside an open modal, hear no key. Pointer events still reach a
//! child that routes them.

mod place_support;
mod publisher_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};
use place_support::Heard;
use publisher_support::{node, PART_SIZE};

/// `Kind` names what a `Forwarder` publishes under its id.
enum Kind {
    /// A secure field, with the child placed inside it.
    SecureField,
    /// A modal dialog that owns the given node, with the child placed beside it.
    ModalOwning(NodeId),
}

/// `Forwarder` publishes a focusable node under its id, as `kind` says, and declares it as its
/// focus stop. It hands every event to its child.
struct Forwarder {
    id: NodeId,
    kind: Kind,
    child: Child,
}

/// `Child` publishes a text node under each of `nodes` and records each event it gets.
struct Child {
    id: NodeId,
    nodes: Vec<NodeId>,
    heard: Heard,
}

impl Widget for Forwarder {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let rect = Rect::new(0.0, 0.0, PART_SIZE.w, PART_SIZE.h);
        cx.dispatch_child(rect, &mut self.child, ev)
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.id]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(match self.kind {
            Kind::SecureField => {
                let mut field = node(self.id, Role::SecureTextField, b);
                field.states = States::FOCUSABLE | States::EDITABLE;
                b.with_node(field, |b| {
                    let _ = b.build_child(&self.child);
                })
            }
            Kind::ModalOwning(owned) => {
                let mut dialog = node(self.id, Role::Dialog, b);
                dialog.states = States::MODAL | States::FOCUSABLE;
                dialog.relations.owns.push(owned);
                let id = b.add_leaf(dialog);
                let _ = b.build_child(&self.child);
                id
            }
        })
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

impl Widget for Child {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let ids: Vec<NodeId> = (self.nodes.iter())
            .map(|&id| b.add_leaf(node(id, Role::Text, b)))
            .collect();
        ids.first().copied()
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `forwarding` mounts a forwarder of `kind` over a child with `nodes`, focuses the forwarder's
/// node and types a key. It gives the app and what the child heard.
fn forwarding(kind: Kind, nodes: Vec<NodeId>) -> (App, Heard) {
    let heard = Heard::default();
    let child = Child {
        id: NodeId::next(),
        nodes,
        heard: heard.clone(),
    };
    let id = NodeId::next();
    let mut app = App::new(Box::new(Forwarder { id, kind, child }), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert!(app.set_focus(Some(id)).0, "the forwarder took no focus");
    let _ = app.handle(Event::Key {
        key: Key::Char('p'),
        mods: Mods::NONE,
        down: true,
    });
    (app, heard)
}

#[test]
fn a_secure_field_that_forwards_a_key_never_hands_it_to_its_sealed_child() {
    let (_, heard) = forwarding(Kind::SecureField, vec![NodeId::next()]);
    assert!(
        heard.borrow().is_empty(),
        "the sealed child heard {:?}",
        heard.borrow()
    );
}

#[test]
fn a_modal_host_that_forwards_a_key_never_hands_it_to_a_child_across_the_modal() {
    let owned = NodeId::next();
    let (mut app, heard) = forwarding(Kind::ModalOwning(owned), vec![owned, NodeId::next()]);
    assert!(
        heard.borrow().is_empty(),
        "the child across heard {:?}",
        heard.borrow()
    );
    let _ = app.handle(Event::MouseDown {
        at: Point::new(4.0, 4.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert_eq!(heard.borrow().len(), 1, "the child across missed the click");
}
