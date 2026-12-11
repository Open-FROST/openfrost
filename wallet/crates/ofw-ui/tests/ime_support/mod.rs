//! `Scene` mounts a composing text field beside a `Covering`, a widget that can cover the field
//! with a modal, lock the window or take the field's ids, for the composition cancel tests.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Column, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

use crate::publisher_support::{node, PART_SIZE};

pub type Heard = Rc<RefCell<Vec<Event>>>;

/// `Composer` publishes a focusable text field under its id while `shown` holds. It records each
/// event it gets and writes the clipboard on each one.
struct Composer {
    id: NodeId,
    shown: Rc<Cell<bool>>,
    heard: Heard,
}

/// `Cover` names what a `Covering` does.
#[derive(Clone, Copy)]
pub enum Cover {
    /// The widget publishes nothing.
    Off,
    /// The widget publishes a modal dialog.
    Modal,
    /// The widget publishes two nodes on one id, which locks the window.
    Clash,
    /// The widget answers this id, the composer's, which locks the window.
    Twin(NodeId),
    /// The widget publishes a real node under this id, colliding with the composer.
    Duplicate(NodeId),
    /// The widget both answers this id and publishes a real node under it.
    TwinDuplicate(NodeId),
    /// The widget declares a focus stop on this id.
    Stray(NodeId),
}

/// `Covering` does what its shared `Cover` says. It records each event it gets.
struct Covering {
    id: NodeId,
    cover: Rc<Cell<Cover>>,
    heard: Heard,
}

/// `Scene` is a covering first and a composer after it, in one column.
pub struct Scene {
    pub app: App,
    /// This id is the composer's id and the id of its field.
    pub id: NodeId,
    pub cover: Rc<Cell<Cover>>,
    pub shown: Rc<Cell<bool>>,
    /// These are the events the composer heard.
    pub heard: Heard,
    /// These are the events the covering heard.
    pub decoy: Heard,
}

/// `scene` mounts a scene and focuses the composer.
pub fn scene() -> Scene {
    let (heard, decoy) = (Heard::default(), Heard::default());
    let (cover, shown) = (Rc::new(Cell::new(Cover::Off)), Rc::new(Cell::new(true)));
    let composer = Composer {
        id: NodeId::next(),
        shown: shown.clone(),
        heard: heard.clone(),
    };
    let id = composer.id;
    let covering = Covering {
        id: NodeId::next(),
        cover: cover.clone(),
        heard: decoy.clone(),
    };
    let root = Column::new().push(covering).push(composer);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    Scene {
        app,
        id,
        cover,
        shown,
        heard,
        decoy,
    }
}

impl Scene {
    /// `turn` makes the covering do what `cover` says from the next publish on, and publishes.
    pub fn turn(&mut self, cover: Cover) {
        self.cover.set(cover);
        let _ = self.app.update_root(|_, _| ());
    }

    /// `heard_one_cancel` reports whether the composer heard one empty preedit and nothing else.
    pub fn heard_one_cancel(&self) -> bool {
        let heard = self.heard.borrow();
        matches!(heard.as_slice(), [Event::ImePreedit { text, caret: 0 }] if text.is_empty())
    }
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
        cx.set_clipboard(self, "copied".into());
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.id, Role::TextField, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
        self.shown.get().then(|| b.add_leaf(field))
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
        match self.cover.get() {
            Cover::Twin(id) | Cover::TwinDuplicate(id) => id,
            _ => self.id,
        }
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        match self.cover.get() {
            Cover::Stray(id) => vec![id],
            _ => Vec::new(),
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut dialog = node(self.id, Role::Dialog, b);
        match self.cover.get() {
            Cover::Modal => {
                dialog.states = States::MODAL;
                Some(b.add_leaf(dialog))
            }
            Cover::Clash => {
                let _ = b.add_leaf(node(self.id, Role::Text, b));
                Some(b.add_leaf(dialog))
            }
            Cover::Duplicate(id) | Cover::TwinDuplicate(id) => {
                Some(b.add_leaf(node(id, Role::Button, b)))
            }
            _ => None,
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
