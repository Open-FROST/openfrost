//! Shared focus fixtures and the publication contract for one turn.

use ofw_ui::{A11yEvent, App, Button, Column, Dialog, NodeId, Widget};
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

#[path = "../common/probe.rs"]
mod probe;

use ofw_ui::{MenuEntry, MenuLayer, MenuSpec, Point, Size};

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

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    PaintCx, Rect, Role,
};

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
