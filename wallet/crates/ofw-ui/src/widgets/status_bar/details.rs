use super::StatusBar;
use crate::{Event, EventCx, Handled, Key, MouseButton, Point, Rect, Widget};

impl StatusBar {
    /// Temporarily show a fixed application notice in the backend slot.
    /// Returns true if the caller must refresh layout. Details still opens.
    pub fn set_notice(&mut self, notice: Option<&'static str>) -> bool {
        let changed = self.notice != notice;
        self.notice = notice;
        changed
    }

    /// Make the status landmark actionable and leave at least `reserve`
    /// logical points for the workspace above it. Enter, Space, a click
    /// or an accessibility press invokes the same action.
    pub fn on_details(mut self, reserve: f32, open: impl Fn() + 'static) -> Self {
        self.tab_stop = true;
        self.reserve = crate::geometry::non_neg(reserve);
        self.details = Some(Box::new(open));
        self
    }

    pub(super) fn open_details(&self) -> bool {
        let Some(open) = &self.details else {
            return false;
        };
        open();
        true
    }
    pub(super) fn details_event(&self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) || !self.focusable() || cx.has_live_capture() {
            return Handled::No;
        }
        let activate = match *ev {
            Event::Key {
                key: Key::Enter | Key::Space,
                mods,
                down: true,
            } => !mods.any() && cx.is_focused(self, self.id),
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                ..
            } => Rect::from_origin_size(Point::ZERO, self.size).contains(at),
            _ => false,
        };
        if activate && self.open_details() {
            cx.request_layout(self);
            Handled::Yes
        } else {
            Handled::No
        }
    }
}
