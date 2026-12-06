//! This module connects [`EffectHost`] to the main-thread `AppState`, view, menu and pasteboard.

use ofw_ui::{Cursor, Event, Point};

use crate::app::{active_handles, active_menu_handles, dispatch_event, with_state, with_state_mut};
use crate::effects::{is_secure_focus, EffectHost};
use crate::menu::MacMenuItem;
use crate::{clipboard, menu_mac, view};

pub(crate) struct MacEffectHost;

impl EffectHost for MacEffectHost {
    fn is_secure_focus(&self) -> bool {
        with_state(|s| is_secure_focus(&s.app.a11y_snapshot())).unwrap_or(true)
    }

    fn set_cursor(&mut self, cursor: Cursor) {
        with_state_mut(|s| s.cursor = cursor);
        view::apply_cursor(cursor);
    }

    fn write_clipboard(&mut self, text: &str) {
        clipboard::write_text(text);
    }

    fn popup_context_menu(&mut self, items: &[MacMenuItem], at: Point) -> bool {
        let Some((view_ptr, target_ptr)) = active_menu_handles() else {
            return false;
        };
        menu_mac::popup_context_menu(items, at, view_ptr, target_ptr)
    }

    fn take_right_down_point(&mut self) -> Option<Point> {
        with_state_mut(|s| s.right_down.take()).flatten()
    }

    fn dispatch_event(&mut self, ev: Event) {
        dispatch_event(ev);
    }

    fn request_redraw(&mut self) {
        if let Some((view_ptr, _)) = active_handles() {
            view::request_redraw(view_ptr);
        }
    }
}
