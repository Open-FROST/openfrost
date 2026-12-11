//! These tests verify that a widget matches its node by live id. A widget that caches its key's
//! first id, and builds its node through the key, keeps focus, actions and the pointer capture
//! after its key's id retires.

mod publisher_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, Event, EventCx, Handled,
    LayoutCx, Mods, MouseButton, NodeId, NodeIdMap, PaintCx, Point, Role, Size, States, Theme,
    Widget,
};
use publisher_support::{node, PART_SIZE};

/// `Button` holds `id` and builds a pressable button through `key`, or under `id` without one. It
/// records whether the app told it that it holds focus and the pointer capture.
struct Button {
    id: NodeId,
    key: Option<A11yKey>,
    focused: Rc<Cell<bool>>,
    captured: Rc<Cell<bool>>,
}

impl Widget for Button {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.focused.set(cx.is_focused(self, self.id));
        match ev {
            Event::MouseDown { .. } => {
                let live = self.key.clone().map_or(self.id, |key| cx.id_for_key(key));
                cx.capture_pointer(self, live);
            }
            Event::MouseMove { .. } => self.captured.set(cx.has_pointer_capture(self, self.id)),
            _ => {}
        }
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let id = self.key.clone().map_or(self.id, |key| b.id_for_key(key));
        let mut button = node(id, Role::Button, b);
        button.states = States::FOCUSABLE;
        button.actions.press = true;
        Some(b.add_leaf(button))
    }
    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id == self.id && action == A11yAction::Press {
            A11yResult::Handled
        } else {
            A11yResult::Unsupported
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct Probe {
    focused: Rc<Cell<bool>>,
    captured: Rc<Cell<bool>>,
}

impl Probe {
    fn new() -> Probe {
        Probe {
            focused: Rc::new(Cell::new(false)),
            captured: Rc::new(Cell::new(false)),
        }
    }

    fn button(&self, id: NodeId, key: Option<A11yKey>) -> Box<dyn Widget> {
        Box::new(Button {
            id,
            key,
            focused: self.focused.clone(),
            captured: self.captured.clone(),
        })
    }
}

const INSIDE: Point = Point::new(10.0, 10.0);

/// `assert_matches_its_node` checks that the widget holding `raw` takes focus through it, hears
/// that it holds focus, takes a press on its node and keeps the pointer capture it asked for.
fn assert_matches_its_node(app: &mut App, probe: &Probe, raw: NodeId) {
    assert!(app.set_focus(Some(raw)).0, "the cached id took no focus");
    let _ = app.handle(Event::Text("a".into()));
    assert!(
        probe.focused.get(),
        "the widget doesn't know it holds focus"
    );
    let live = app.focus().expect("the button holds focus");
    let (result, _) = app.perform_a11y(live, A11yAction::Press, None);
    assert_eq!(result, A11yResult::Handled, "the press missed the widget");
    let (button, mods, clicks) = (MouseButton::Left, Mods::NONE, 1);
    let down = Event::MouseDown {
        at: INSIDE,
        button,
        mods,
        clicks,
    };
    let _ = app.handle(down);
    let _ = app.handle(Event::MouseMove { at: INSIDE, mods });
    assert!(probe.captured.get(), "the widget lost its pointer capture");
}

#[test]
fn widget_that_caches_its_keys_first_id_matches_its_node_after_each_hide() {
    for hides in 0..3 {
        let key = A11yKey::widget("btn");
        let mut id_map = NodeIdMap::new();
        let raw = id_map.id_for_key(key.clone());
        let probe = Probe::new();
        let mut app =
            App::with_id_map(probe.button(raw, Some(key.clone())), Theme::light(), id_map);
        for _ in 0..hides {
            let _ = app.set_root(Box::new(ofw_ui::Column::new()));
            let _ = app.set_root(probe.button(raw, Some(key.clone())));
        }
        assert_matches_its_node(&mut app, &probe, raw);
    }
}

#[test]
fn cached_widget_shown_again_after_a_rebuilt_one_matches_its_node() {
    let key = A11yKey::widget("btn");
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(key.clone());
    let probe = Probe::new();
    let mut app = App::with_id_map(probe.button(raw, None), Theme::light(), id_map);
    let _ = app.set_root(Box::new(ofw_ui::Column::new()));
    let alias = app.id_for_key(key);
    let _ = app.set_root(probe.button(alias, None));
    let _ = app.set_root(probe.button(raw, None));
    assert_matches_its_node(&mut app, &probe, raw);
}
