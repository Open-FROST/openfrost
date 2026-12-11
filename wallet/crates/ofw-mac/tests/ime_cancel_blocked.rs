//! These tests verify that the host cancels a discarded composition on its owner even when a modal
//! or the lock keeps all other input from that owner.

mod common;

use std::cell::Cell;
use std::rc::Rc;

use common::probe::{Probe, ProbeHandle};
use ofw_mac::secure::SecureInputState;
use ofw_mac::text_input::{
    drive_discard_composition, drive_set_marked_text, drive_sync_focus, sync_focus_state, ImeState,
    Utf16Range,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

const COVER_SIZE: Size = Size::new(120.0, 32.0);

/// `Cover` names what a `Covering` widget publishes.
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

impl Widget for Covering {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        COVER_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut dialog = A11yNode::new(self.id, Role::Dialog, "Cover", b.bounds(COVER_SIZE));
        match self.cover.get() {
            Cover::Off => None,
            Cover::Modal => {
                dialog.states = States::MODAL;
                Some(b.add_leaf(dialog))
            }
            Cover::Clash => {
                let _ = b.add_leaf(A11yNode::new(self.id, Role::Text, "", b.bounds(COVER_SIZE)));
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

/// `composing` focuses a probe, marks text on it and then turns on `cover` beside it.
fn composing(cover: Cover) -> (App, ImeState, ProbeHandle) {
    let (probe, handle) = Probe::new(Role::TextField, "");
    let shared = Rc::new(Cell::new(Cover::Off));
    let covering = Covering {
        id: NodeId::next(),
        cover: shared.clone(),
    };
    let root = Column::new().push(probe).push(covering);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(handle.id)).0);
    let mut ime = ImeState::new();
    let (marked, caret) = (Utf16Range::new(2, 0), Utf16Range::NOT_FOUND);
    drive_set_marked_text(&mut app, &mut ime, "ni".into(), marked, caret);
    assert_eq!(*handle.preedit.borrow(), "ni");
    shared.set(cover);
    let _ = app.update_root(|_, _| ());
    (app, ime, handle)
}

#[test]
fn a_discard_behind_a_modal_cancels_the_owner() {
    let (mut app, mut ime, probe) = composing(Cover::Modal);
    drive_discard_composition(&mut app, &mut ime);
    assert!(!ime.has_marked_text());
    assert_eq!(
        *probe.preedit.borrow(),
        "",
        "the owner kept its marked text"
    );
}

#[test]
fn a_lock_that_takes_focus_cancels_the_owner_through_the_driver() {
    let (mut app, mut ime, probe) = composing(Cover::Clash);
    assert!(app.is_locked());
    assert!(drive_sync_focus(&mut app, &mut ime));
    assert_eq!(
        *probe.preedit.borrow(),
        "",
        "the owner kept its marked text"
    );
}

#[test]
fn a_lock_that_takes_focus_cancels_the_owner_through_the_host_sync() {
    let (mut app, mut ime, probe) = composing(Cover::Clash);
    let (mut secure, mut effects) = (SecureInputState::new(), Vec::new());
    assert!(sync_focus_state(
        &mut app,
        &mut ime,
        &mut secure,
        &mut effects
    ));
    assert_eq!(
        *probe.preedit.borrow(),
        "",
        "the owner kept its marked text"
    );
}
