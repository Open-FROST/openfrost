//! This module connects [`EffectHost`] and menu-bar paste validation to main-thread `AppState`.

use ofw_ui::{Announcement, Cursor, Event, NodeId, Point};

use crate::app::{
    active_handles, active_menu_handles, dispatch_event_mut, is_headless, try_with_state,
    try_with_state_mut, with_state_mut,
};
use crate::app_host::deliver_to_opener_mut;
use crate::app_keys::with_headless_event;
use crate::effects::{
    is_secure_focus, route_context_menu_command, run_effect_batch, EffectBatch, EffectHost,
};
use crate::menu::{MacMenuItem, MenuAction::Context, CMD_PASTE};
use crate::objc::{sel, YES};
use crate::objc_msg::send_bool_0;
use crate::secure_keys::{can_paste_into_snapshot, read_paste_guarded};
use crate::wipe::WipeEventGuard;
use crate::{app_ime, clipboard, menu_mac, view};

#[derive(Clone, Copy, PartialEq, Eq)]
struct PasteToken {
    host_gen: u64,
    lifecycle_gen: u64,
    focus: Option<NodeId>,
    focus_changes: u64,
    ime_epoch: u64,
}

fn paste_token() -> Option<PasteToken> {
    let (token, win_ptr) = try_with_state(|s| {
        let ready = s.window_open
            && !s.headless
            && !s.app.is_locked()
            && s.secure_input.is_window_key()
            && s.secure_input.is_app_active();
        if !ready {
            return None;
        }
        let snap = s.app.a11y_snapshot();
        can_paste_into_snapshot(&snap).then_some((
            PasteToken {
                host_gen: s.host_gen,
                lifecycle_gen: s.lifecycle_gen,
                focus: snap.focus,
                focus_changes: s.app.focus_changes(),
                ime_epoch: s.ime.epoch,
            },
            s.window,
        ))
    })
    .flatten()?;
    // SAFETY: `win_ptr` is null or the live `NSWindow` owned by `STATE` on the main thread.
    let key_ok = win_ptr.is_null() || unsafe { send_bool_0(win_ptr, sel(c"isKeyWindow")) == YES };
    key_ok.then_some(token)
}

/// `handle_menu_bar_command` validates paste eligibility before reading `NSPasteboard` and
/// translates menu bar item tags into toolkit events.
pub fn handle_menu_bar_command(id: u32) {
    if try_with_state(|s| s.window_open && !s.app.is_locked()) != Some(true) {
        return;
    }
    if crate::preferences::text_command(id) {
        return;
    }
    let clip = if id == CMD_PASTE {
        let Some(text) = read_paste_guarded(paste_token, clipboard::read_text) else {
            return;
        };
        Some(text)
    } else {
        None
    };
    app_ime::handle_menu_bar_command(id, clip);
}

/// `handle_context_menu_command` delivers a context menu item id to the menu's opener.
pub fn handle_context_menu_command(id: u32) {
    route_context_menu_command(&mut MacEffectHost, id);
}

/// `apply_effect_batch` executes platform effects with no `STATE` borrow held.
pub fn apply_effect_batch(batch: EffectBatch) {
    run_effect_batch(&mut MacEffectHost, batch);
}

pub(crate) struct MacEffectHost;

impl EffectHost for MacEffectHost {
    fn is_secure_focus(&self) -> bool {
        try_with_state(|s| is_secure_focus(&s.app.a11y_snapshot())).unwrap_or(true)
    }

    fn is_locked(&self) -> bool {
        try_with_state(|s| !s.window_open || s.app.is_locked()).unwrap_or(true)
    }

    fn lifecycle_gen(&self) -> u64 {
        try_with_state(|s| {
            if s.window_open && !s.app.is_locked() {
                s.lifecycle_gen
            } else {
                u64::MAX
            }
        })
        .unwrap_or(u64::MAX)
    }

    fn set_cursor(&mut self, cursor: Cursor) {
        let apply = try_with_state_mut(|s| {
            if !s.window_open || s.app.is_locked() {
                return false;
            }
            s.cursor = cursor;
            !s.headless
        });
        if apply == Some(true) {
            view::apply_cursor(cursor);
        }
    }

    fn write_clipboard(&mut self, text: &str) {
        let allow = try_with_state_mut(|s| {
            if !s.window_open || s.app.is_locked() {
                return false;
            }
            if s.headless {
                s.headless_effects.clipboard_suppressed += 1;
                return false;
            }
            true
        });
        if allow == Some(true) {
            clipboard::write_text(text);
        }
    }

    fn popup_context_menu(&mut self, items: &[MacMenuItem], at: Point) -> bool {
        if is_headless() {
            let choice = with_state_mut(|s| {
                s.headless_effects.menu_suppressed += 1;
                s.headless_effects.context_choice.take()
            });
            if let Some((event, id)) = choice.flatten() {
                // SAFETY: `HeadlessA11y::script_context_choice` keeps `event` null or live until
                // a context menu opens, and this one is opening.
                unsafe { with_headless_event(event, || menu_mac::choose_item(Context(id))) };
            }
            return false;
        }
        let Some((view_ptr, target_ptr)) = active_menu_handles() else {
            return false;
        };
        // SAFETY: `active_menu_handles` returns live `OFWView` and `OFWMenuTarget` owned by `STATE`.
        unsafe { menu_mac::popup_context_menu(items, at, view_ptr, target_ptr) }
    }

    fn replace_menu_opener(&mut self, opener: Option<NodeId>) -> Option<NodeId> {
        with_state_mut(|s| std::mem::replace(&mut s.menu_opener, opener)).flatten()
    }

    fn menu_opener(&self) -> Option<NodeId> {
        try_with_state(|s| s.menu_opener).flatten()
    }

    fn deliver_to_opener_mut(&mut self, id: NodeId, ev: &mut Event) {
        let _ = deliver_to_opener_mut(id, ev);
    }

    fn take_right_down_point(&mut self) -> Option<Point> {
        with_state_mut(|s| s.right_down.take()).flatten()
    }

    fn dispatch_event(&mut self, mut ev: Event) {
        let guard = WipeEventGuard(&mut ev);
        let _ = dispatch_event_mut(guard.0);
    }

    fn request_redraw(&mut self) {
        if is_headless() {
            return;
        }
        if let Some((view_ptr, _)) = active_handles() {
            // SAFETY: `active_handles` returns the live `OFWView` owned by `STATE`.
            unsafe { view::request_redraw(view_ptr) };
        }
    }

    fn announce(&mut self, announcement: &Announcement) {
        let allow = try_with_state_mut(|s| {
            if !s.window_open || s.app.is_locked() {
                return false;
            }
            if s.headless {
                s.headless_effects.announcements_suppressed += 1;
                return false;
            }
            true
        });
        if allow == Some(true) {
            crate::a11y::post_announcement(announcement);
        }
    }
}
