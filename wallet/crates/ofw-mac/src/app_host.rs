//! This module connects [`EffectHost`] to the main-thread `AppState`, view, menu and pasteboard.

use ofw_ui::{Cursor, Event, Handled, NodeId, Point};

use crate::app::{active_handles, active_menu_handles, dispatch_event, with_state, with_state_mut};
use crate::effects::{is_secure_focus, run_effect_batch, EffectBatch, EffectHost};
use crate::menu::{MacMenuItem, CMD_PASTE};
use crate::objc::Id;
use crate::secure::SecureInputTransition;
use crate::secure_mac::apply_secure_input;
use crate::{app_ime, clipboard, menu_mac, view};

pub(crate) type HostStep = (Handled, EffectBatch, SecureInputTransition, Option<Id>);

pub(crate) fn finish_host_step(step: Option<HostStep>) -> Handled {
    let Some((handled, batch, sec_step, discard)) = step else {
        return Handled::No;
    };
    if let Some(view_ptr) = discard {
        app_ime::discard_native_input_context(view_ptr);
    }
    apply_secure_input(sec_step);
    apply_effect_batch(batch);
    handled
}

/// `deliver_to_node` sends `ev` directly to `id` through `App::deliver_to` and applies effects.
pub fn deliver_to_node(id: NodeId, ev: Event) -> Handled {
    let step = with_state_mut(|state| {
        if !state.window_open {
            return None;
        }
        let sec_before = is_secure_focus(&state.app.a11y_snapshot());
        let (handled, mut effects) = state.app.deliver_to(id, ev);
        let (sec_step, discard) = state.sync_focus_state(&mut effects);
        let sec_after = is_secure_focus(&state.app.a11y_snapshot());
        let batch = EffectBatch::new(sec_before || sec_after, effects);
        Some((handled, batch, sec_step, discard))
    })
    .flatten();
    finish_host_step(step)
}

/// `handle_menu_bar_command` translates a menu bar item tag into a toolkit event.
pub fn handle_menu_bar_command(id: u32) {
    let clip = if id == CMD_PASTE {
        clipboard::read_text()
    } else {
        None
    };
    app_ime::handle_menu_bar_command(id, clip);
}

/// `handle_context_menu_command` delivers a context menu item id as [`Event::MenuCommand`].
pub fn handle_context_menu_command(id: u32) {
    let _ = dispatch_event(Event::MenuCommand(id));
}

/// `apply_effect_batch` executes platform effects with no `STATE` borrow held.
pub fn apply_effect_batch(batch: EffectBatch) {
    run_effect_batch(&mut MacEffectHost, batch);
}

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
        // SAFETY: `active_menu_handles` returns the live `OFWView` and `OFWMenuTarget` owned by `STATE`.
        unsafe { menu_mac::popup_context_menu(items, at, view_ptr, target_ptr) }
    }

    fn take_right_down_point(&mut self) -> Option<Point> {
        with_state_mut(|s| s.right_down.take()).flatten()
    }

    fn dispatch_event(&mut self, ev: Event) {
        let _ = dispatch_event(ev);
    }

    fn request_redraw(&mut self) {
        if let Some((view_ptr, _)) = active_handles() {
            // SAFETY: `active_handles` returns the live `OFWView` owned by `STATE`.
            unsafe { view::request_redraw(view_ptr) };
        }
    }
}
