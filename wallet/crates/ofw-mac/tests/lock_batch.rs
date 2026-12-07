//! These tests verify that a key press stops at a lock or an unlock. A lock clears focus and turns
//! secure input on, so the press's later events never cross that turn.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_mac::secure::{plan_key_down, KeyDownPlan};
use ofw_mac::text_input::{drive_batch, EventBatch};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Event, EventCx,
    Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Role, Size, Theme, Widget,
};

const PART_SIZE: Size = Size::new(120.0, 32.0);

/// `Texts` records the text that reaches a part.
type Texts = Rc<RefCell<Vec<String>>>;

/// `Part` records the text that reaches it in `texts` and declines every event. A key press sets
/// `on_key`. It builds `children`, then a button under the id `key` maps to while `shown` holds.
struct Part {
    id: NodeId,
    key: Option<A11yKey>,
    shown: Rc<Cell<bool>>,
    texts: Texts,
    on_key: Rc<Cell<bool>>,
    children: Vec<Part>,
}

/// `part` builds a part under `id` without a key or children.
fn part(id: NodeId) -> Part {
    Part {
        id,
        key: None,
        shown: Rc::new(Cell::new(true)),
        texts: Rc::default(),
        on_key: Rc::default(),
        children: Vec::new(),
    }
}

/// `button` builds a part that publishes a button under the id `key` maps to.
fn button(key: &A11yKey) -> Part {
    Part {
        key: Some(key.clone()),
        ..part(NodeId::next())
    }
}

impl Widget for Part {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Text(text) => self.texts.borrow_mut().push(text.clone()),
            Event::Key { down: true, .. } => self.on_key.set(true),
            _ => {}
        }
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        for child in &self.children {
            let _ = b.build_child(child);
        }
        let key = self.key.clone().filter(|_| self.shown.get())?;
        let id = b.id_for_key(key);
        Some(b.add_leaf(A11yNode::new(id, Role::Button, "Part", b.bounds(PART_SIZE))))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.children.iter().map(|c| c as &dyn Widget).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.children
            .iter_mut()
            .map(|c| c as &mut dyn Widget)
            .collect()
    }
}

/// `assert_no_text` checks that no text reached the part that records into `texts`.
fn assert_no_text(texts: &Texts) {
    assert!(
        texts.borrow().is_empty(),
        "text reached {:?}",
        texts.borrow()
    );
}

/// `press_a` is the press of the `a` key.
fn press_a() -> Event {
    Event::Key {
        key: Key::Char('a'),
        mods: Mods::NONE,
        down: true,
    }
}

/// `lock_that_ends_on_the_next_build` mounts a root part, with no focus, above two parts that hold
/// two ids of one key. The key's button leaves in the same build. During that build both ids
/// resolve to the key's live id, so the window locks. The build then retires that id, so the next
/// build unlocks the window. It returns the app and the text that reached the root.
fn lock_that_ends_on_the_next_build() -> (App, Texts) {
    let key = A11yKey::widget("pin");
    let mut id_map = NodeIdMap::new();
    let first = id_map.id_for_key(key.clone());
    let mut app = App::with_id_map(Box::new(button(&key)), Theme::light(), id_map);
    let _ = app.set_root(Box::new(part(NodeId::next())));
    let second = app.id_for_key(key.clone());
    let _ = app.set_root(Box::new(button(&key)));
    let root = Part {
        children: vec![part(first), part(second)],
        ..part(NodeId::next())
    };
    let texts = root.texts.clone();
    let _ = app.set_root(Box::new(root));
    (app, texts)
}

#[test]
fn key_press_stops_at_the_unlock_it_causes() {
    let (mut app, texts) = lock_that_ends_on_the_next_build();
    assert!(app.is_locked(), "the shared key didn't lock the window");
    assert_eq!(app.focus(), None);

    let snap = app.a11y_snapshot();
    let KeyDownPlan::Direct(batch) = plan_key_down(&snap, Some(press_a()), Some("a")) else {
        panic!("a key in a locked window went to the input method");
    };
    drive_batch(&mut app, batch);
    assert!(!app.is_locked(), "the key press didn't unlock the window");
    assert_no_text(&texts);
}

#[test]
fn key_press_stops_at_the_lock_it_causes() {
    let key = A11yKey::widget("pin");
    let copy = Part {
        shown: Rc::new(Cell::new(false)),
        ..button(&key)
    };
    let root = Part {
        on_key: copy.shown.clone(),
        children: vec![button(&key), copy],
        ..part(NodeId::next())
    };
    let texts = root.texts.clone();
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(!app.is_locked());
    let start = app.focus_changes();

    let batch = EventBatch::new(None, vec![press_a(), Event::Text("a".into())]);
    drive_batch(&mut app, batch);
    assert!(app.is_locked(), "the key press didn't lock the window");
    assert_eq!(
        app.focus_changes(),
        start + 1,
        "the lock was no secure turn"
    );
    assert_no_text(&texts);
}
