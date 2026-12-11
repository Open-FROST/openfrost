//! This test verifies that focus survives when a container replaces its focused child with a new
//! widget on the same persistent key, and again when the app swaps in a new root.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::TestButton;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Point, Rect, Size, States, Theme, Widget,
};

/// `KEY` is the persistent key every button here is built on.
const KEY: &str = "rebuilt-btn";

/// `button` makes the button a host holds, on `id`, counting presses in `presses`.
fn button(id: NodeId, presses: &Rc<RefCell<usize>>) -> TestButton {
    TestButton::new(id, "Sign", Size::new(100.0, 32.0), presses.clone())
}

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

/// `RebuildingHost` holds one button. On `u` it replaces the button with a new one on the same
/// key.
struct RebuildingHost {
    id: NodeId,
    child: Box<dyn Widget>,
    size: Size,
    presses: Rc<RefCell<usize>>,
}

impl Widget for RebuildingHost {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.child.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            self.child.as_ref(),
        );
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Char('u'),
                down: true,
                ..
            }
        ) {
            let btn_id = cx.id_for_key(A11yKey::widget(KEY));
            self.child = Box::new(button(btn_id, &self.presses));
            cx.request_layout(self);
            return Handled::Yes;
        }
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(self.child.as_ref())
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.child.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}

/// `mount` mounts a host around a button on `KEY`, moves focus to the button and gives its id.
fn mount(presses: &Rc<RefCell<usize>>) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let btn_id = ids.id_for_key(A11yKey::widget(KEY));
    let host = RebuildingHost {
        id: NodeId::next(),
        child: Box::new(button(btn_id, presses)),
        size: Size::ZERO,
        presses: presses.clone(),
    };
    let mut app = App::with_id_map(Box::new(host), Theme::light(), ids);
    app.resize(Size::new(240.0, 120.0), 1.0);
    app.handle(key_down(Key::Tab));
    (app, btn_id)
}

#[test]
fn focus_survives_widget_tree_rebuild_with_same_persistent_key() {
    let presses = Rc::new(RefCell::new(0));
    let (mut app, btn_id) = mount(&presses);
    assert_eq!(app.focus(), Some(btn_id));
    let rev_before = app.a11y_snapshot().revision;

    app.handle(key_down(Key::Char('u')));
    assert_eq!(app.focus(), Some(btn_id));
    let s_after = app.a11y_snapshot();
    assert_eq!(s_after.revision, rev_before);
    assert_eq!(s_after.focus, Some(btn_id));
    let states = s_after.node(btn_id).unwrap().states;
    assert!(states.contains(States::FOCUSED));

    let same_id = app.id_for_key(A11yKey::widget(KEY));
    assert_eq!(same_id, btn_id);
    let _ = app.set_root(Box::new(Column::new().push(button(same_id, &presses))));
    assert_eq!(app.focus(), Some(btn_id));
    assert_eq!(app.a11y_snapshot().focus, Some(btn_id));
    app.handle(key_down(Key::Enter));
    assert_eq!(*presses.borrow(), 1);
}
