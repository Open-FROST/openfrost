//! Shared focus fixtures and the publication contract for one turn.

mod host;
#[path = "../common/probe.rs"]
mod probe;

pub use host::Host;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, App, Button, Column,
    Dialog, Event, EventCx, Handled, Key, LayoutCx, MenuEntry, MenuLayer, MenuSpec, Mods,
    MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, Widget,
};
use std::any::Any;

#[track_caller]
pub fn check(app: &mut App, focus: Option<NodeId>, events: &[A11yEvent]) {
    assert_eq!(app.focus(), focus);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.focus, focus);
    snap.validate().unwrap();
    assert_eq!(app.take_a11y_events(), events);
}

pub fn cast<T: Widget>(widget: &mut dyn Widget) -> &mut T {
    (widget as &mut dyn Any).downcast_mut().unwrap()
}

pub fn get<T: Widget>(widget: &dyn Widget) -> &T {
    (widget as &dyn Any).downcast_ref().unwrap()
}

pub fn update<T: Widget>(app: &mut App, change: impl FnOnce(&mut T)) {
    let _ = app.update_root(|root, _| change(cast(root)));
}

pub fn buttons(ids: &[NodeId]) -> Column {
    ids.iter().enumerate().fold(Column::new(), |col, (i, &id)| {
        col.push(Button::new(format!("Choice {i}")).with_id(id))
    })
}

pub fn dialog(bg: impl Widget, sheet: NodeId, heading: NodeId, ids: &[NodeId]) -> Dialog {
    Dialog::new(bg, buttons(ids))
        .sheet_id(sheet)
        .heading_id(heading)
}

pub fn capture(id: NodeId) -> probe::PointerProbe {
    probe::PointerProbe::new(id, Size::new(80.0, 40.0), Default::default())
}

pub fn command() -> MenuSpec {
    MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Run".into(),
            key: None,
            enabled: true,
        }],
    }
}

pub fn popup(bg: impl Widget, opener: Option<NodeId>, stop: Option<NodeId>) -> MenuLayer {
    let mut layer = MenuLayer::new(bg);
    let _ = layer.open_at_with_focus("Ctx", command(), Point::new(8.0, 8.0), opener, stop);
    layer
}

/// Duplicate one published id on demand without changing the order of the other stops.
pub struct Lock {
    id: NodeId,
    pub armed: bool,
}

pub fn lock() -> Lock {
    Lock {
        id: NodeId::next(),
        armed: false,
    }
}

impl Widget for Lock {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::ZERO
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if self.armed {
            for _ in 0..2 {
                let _ = b.add_leaf(A11yNode::new(self.id, Role::Group, "Duplicate", Rect::ZERO));
            }
        }
        None
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![]
    }
}

pub fn ids<const N: usize>() -> [NodeId; N] {
    std::array::from_fn(|_| NodeId::next())
}

pub fn screen(root: impl Widget) -> App {
    App::new(Box::new(root), ofw_ui::Theme::light())
}

pub fn press(app: &mut App, key: Key) -> Handled {
    app.handle_event(Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    })
    .0
}

pub fn tab(app: &mut App, shift: bool) -> Handled {
    app.handle_event(Event::Key {
        key: Key::Tab,
        mods: Mods {
            shift,
            ..Mods::NONE
        },
        down: true,
    })
    .0
}

pub fn click(app: &mut App, at: Point) -> Handled {
    app.handle_event(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    })
    .0
}

pub fn named(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}

pub fn action(app: &mut App, id: NodeId, a: A11yAction) {
    assert_eq!(app.perform_a11y(id, a, None).0, A11yResult::Handled);
}

pub fn closed(menu: NodeId, item: NodeId, exposed: &[NodeId], target: NodeId) -> Vec<A11yEvent> {
    use A11yEvent::*;
    let mut events = vec![Destroyed(menu), Destroyed(item)];
    events.extend(exposed.iter().copied().map(StateChanged));
    events.push(FocusChanged(target));
    events
}
