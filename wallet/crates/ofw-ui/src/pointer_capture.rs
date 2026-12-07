//! This module defines [`PointerCapture`] and translates pointer events into a widget's space.

use crate::access::NodeId;
use crate::event::{Event, MouseButton};
use crate::geometry::Point;

/// `PointerCapture` names the widget that holds the pointer, the id it holds it under, and its
/// window origin at capture time, so captured points translate without help from the
/// accessibility tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PointerCapture {
    pub(crate) target: NodeId,
    /// This id is the raw id of the widget that took the capture. Captured events go to it alone.
    pub(crate) holder: NodeId,
    pub(crate) origin: Point,
    pub(crate) live: bool,
    pub(crate) button: Option<MouseButton>,
    /// This field records the keyboard focus node active when the capture settled, so moving
    /// focus away ends the capture.
    pub(crate) focus_stop: Option<NodeId>,
}

impl PointerCapture {
    pub(crate) fn started_by(self, ev: &Event, held: &[MouseButton]) -> PointerCapture {
        let button = match *ev {
            Event::MouseDown { button, .. } => Some(button),
            _ => held.first().copied(),
        };
        PointerCapture { button, ..self }
    }

    pub(crate) fn ends_at(&self, button: MouseButton) -> bool {
        self.button.is_none_or(|own| own == button)
    }
}

/// `translate_event` moves the pointer point of `ev` into the space of a widget at `origin`.
pub(crate) fn translate_event(ev: &Event, origin: Point) -> Event {
    let p = |at: Point| Point::new(at.x - origin.x, at.y - origin.y);
    match *ev {
        Event::MouseDown {
            at,
            button,
            mods,
            clicks,
        } => Event::MouseDown {
            at: p(at),
            button,
            mods,
            clicks,
        },
        Event::MouseUp { at, button, mods } => Event::MouseUp {
            at: p(at),
            button,
            mods,
        },
        Event::MouseMove { at, mods } => Event::MouseMove { at: p(at), mods },
        Event::Scroll { dx, dy, at } => Event::Scroll { dx, dy, at: p(at) },
        _ => ev.clone(),
    }
}
