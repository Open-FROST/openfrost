//! These tests verify that the cancel of a discarded composition reaches the widget that owns the
//! composing node, even behind a modal or while the window is locked. The cancel carries no text,
//! and its effects still pass the clipboard guard.

mod place_support;
mod publisher_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Column, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Role, Size, States, Theme, Widget,
};
use place_support::Heard;
use publisher_support::{node, writes_clipboard, PART_SIZE};

/// `Composer` publishes a focusable text field under its id. It records each event it gets and
/// writes the clipboard on each one.
struct Composer {
    id: NodeId,
    heard: Heard,
}

/// `Cover` names what a `Cover` widget publishes.
#[derive(Clone, Copy)]
enum Cover {
    /// The widget publishes nothing.
    Off,
    /// The widget publishes a modal dialog.
    Modal,
    /// The widget publishes two nodes on one id, which locks the window.
    Clash,
}

/// `Covering` publishes what its shared `Cover` says, under its own id.
struct Covering {
    id: NodeId,
    cover: Rc<Cell<Cover>>,
}

impl Widget for Composer {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        cx.set_clipboard("copied".into());
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.id, Role::TextField, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(field))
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

impl Widget for Covering {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut dialog = node(self.id, Role::Dialog, b);
        match self.cover.get() {
            Cover::Off => None,
            Cover::Modal => {
                dialog.states = States::MODAL;
                Some(b.add_leaf(dialog))
            }
            Cover::Clash => {
                let _ = b.add_leaf(node(self.id, Role::Text, b));
                Some(b.add_leaf(dialog))
            }
        }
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

/// `covered` mounts a composer beside a cover, focuses the composer, then turns on `cover`. It
/// gives the app, the composer's id and what the composer heard.
fn covered(cover: Cover) -> (App, NodeId, Heard) {
    let heard = Heard::default();
    let composer = Composer {
        id: NodeId::next(),
        heard: heard.clone(),
    };
    let id = composer.id;
    let shared = Rc::new(Cell::new(Cover::Off));
    let covering = Covering {
        id: NodeId::next(),
        cover: shared.clone(),
    };
    let root = Column::new().push(composer).push(covering);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    shared.set(cover);
    let _ = app.update_root(|_, _| ());
    heard.borrow_mut().clear();
    (app, id, heard)
}

/// `heard_one_cancel` checks that `heard` holds one empty preedit and nothing else.
fn heard_one_cancel(heard: &Heard) -> bool {
    let heard = heard.borrow();
    matches!(heard.as_slice(), [Event::ImePreedit { text, caret: 0 }] if text.is_empty())
}

#[test]
fn a_cancel_reaches_its_owner_behind_a_modal() {
    let (mut app, id, heard) = covered(Cover::Modal);
    let blocked = app.deliver_to(id, Event::Text("a".into())).0;
    assert!(
        !blocked.is_handled(),
        "the modal let targeted input through"
    );
    let effects = app.cancel_composition(id);
    assert!(heard_one_cancel(&heard), "the owner missed the cancel");
    assert!(writes_clipboard(&effects), "a plain owner's write dropped");
}

#[test]
fn a_cancel_reaches_its_owner_while_locked_and_its_write_drops() {
    let (mut app, id, heard) = covered(Cover::Clash);
    assert!(app.is_locked(), "the clash published");
    let effects = app.cancel_composition(id);
    assert!(heard_one_cancel(&heard), "the owner missed the cancel");
    assert!(!writes_clipboard(&effects), "a write passed the lock");
}

#[test]
fn a_cancel_for_a_node_nobody_published_reaches_no_widget() {
    let (mut app, _, heard) = covered(Cover::Off);
    let effects = app.cancel_composition(NodeId::next());
    assert!(heard.borrow().is_empty() && effects.is_empty());
}
