//! This module connects [`EffectHost`] to the main-thread `AppState`, view, menu and pasteboard.

use ofw_ui::{
    A11yAction, A11yResult, A11yValue, Announcement, App, AppEffect, Cursor, Event, Handled,
    NodeId, Point,
};

use crate::app::{
    active_handles, active_menu_handles, dispatch_event, is_headless, try_with_state,
    try_with_state_mut, with_state, with_state_mut,
};
use crate::effects::{
    is_secure_focus, route_context_menu_command, run_effect_batch, EffectBatch, EffectHost,
};
use crate::menu::{MacMenuItem, CMD_PASTE};
use crate::objc::Id;
use crate::secure::{catch_host_panic, reconcile_loop, CarbonHost, RecoveryHost, SecureInputState};
use crate::secure_mac::MacCarbonHost;
use crate::{app_ime, clipboard, menu_mac, view};

pub(crate) type HostStep = (Handled, EffectBatch, Option<Id>);

struct MacRecoveryHost;

impl CarbonHost for MacRecoveryHost {
    fn enable_secure_input(&mut self) -> i32 {
        MacCarbonHost.enable_secure_input()
    }

    fn disable_secure_input(&mut self) -> i32 {
        MacCarbonHost.disable_secure_input()
    }
}

impl RecoveryHost for MacRecoveryHost {
    fn republish_and_clear_ime(&mut self) {
        with_state_mut(|s| {
            s.app.republish();
            // `App` takes the default cursor as current after a panic, so the stored one follows.
            s.cursor = Cursor::Default;
            s.ime.clear_after_panic();
            s.right_down = None;
            s.menu_opener = None;
            s.secure_input
                .set_secure_focus(is_secure_focus(&s.app.a11y_snapshot()));
        });
        reconcile_secure_input();
        crate::a11y::sync_live_state();
    }

    fn with_secure_state(&mut self, f: &mut dyn FnMut(&mut SecureInputState)) {
        with_state_mut(|s| {
            s.secure_input
                .set_secure_focus(is_secure_focus(&s.app.a11y_snapshot()));
            f(&mut s.secure_input);
        });
    }

    fn discard_input_context(&mut self) {
        if let Some((view_ptr, _)) = active_handles() {
            app_ime::discard_native_input_context(view_ptr);
            // SAFETY: `active_handles` returns the live `OFWView` owned by `STATE`.
            unsafe { view::request_redraw(view_ptr) };
        }
    }
}

/// `catch_app_panic` catches unwinding callback panics and recovers `AppState` and Carbon input.
pub fn catch_app_panic<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    catch_host_panic(fallback, &mut MacRecoveryHost, |_| body())
}

pub(crate) fn reconcile_secure_input() {
    reconcile_loop(
        |f| {
            let _ = with_state_mut(|s| {
                s.secure_input
                    .set_secure_focus(is_secure_focus(&s.app.a11y_snapshot()));
                f(&mut s.secure_input);
            });
        },
        &mut MacCarbonHost,
    );
}

pub(crate) fn finish_host_step(step: Option<HostStep>) -> Handled {
    let Some((handled, batch, discard)) = step else {
        return Handled::No;
    };
    reconcile_secure_input();
    sync_a11y_if_locked();
    if let Some(view_ptr) = discard {
        app_ime::discard_native_input_context(view_ptr);
        reconcile_secure_input();
    }
    apply_effect_batch(batch);
    reconcile_secure_input();
    sync_a11y_if_locked();
    handled
}

fn sync_a11y_if_locked() {
    if try_with_state(|s| s.window_open && s.app.is_locked()) == Some(true) {
        crate::a11y::sync_live_state();
    }
}

/// `perform_a11y_action` dispatches one accessibility action to `App` and syncs the bridge.
pub(crate) fn perform_a11y_action(
    id: NodeId,
    action: A11yAction,
    value: Option<A11yValue>,
) -> A11yResult {
    let outcome = try_with_state_mut(|state| {
        if !state.window_open || state.app.is_locked() {
            return None;
        }
        let before = state.app.a11y_snapshot();
        let (result, mut effects) = state.app.perform_a11y(id, action, value);
        let discard = state.sync_focus_state(&mut effects);
        let after = state.app.a11y_snapshot();
        let batch = EffectBatch::from_snapshots(&before, &after, effects);
        Some((result, (Handled::No, batch, discard)))
    })
    .flatten();
    let Some((result, step)) = outcome else {
        return A11yResult::Unsupported;
    };
    let _ = finish_host_step(Some(step));
    crate::a11y::sync_live_state();
    result
}

/// `deliver_to_node` sends `ev` directly to `id` through `App::deliver_to` and applies effects.
pub fn deliver_to_node(id: NodeId, ev: Event) -> Handled {
    run_app_step(|app| app.deliver_to(id, ev))
}

/// `cancel_composition_of` sends the cancel of a discarded composition to `owner` through
/// `App::cancel_composition` and applies its effects. The cancel passes a modal and the lock.
pub(crate) fn cancel_composition_of(owner: NodeId) {
    let _ = run_app_step(|app| (Handled::No, app.cancel_composition(owner)));
}

/// `run_app_step` runs `step` on the open window's `App`, syncs focus state and applies the
/// effects. It marks the batch secure when a secure field held focus before or after the step.
fn run_app_step(step: impl FnOnce(&mut App) -> (Handled, Vec<AppEffect>)) -> Handled {
    let step = with_state_mut(|state| {
        if !state.window_open {
            return None;
        }
        let before = state.app.a11y_snapshot();
        let (handled, mut effects) = step(&mut state.app);
        let discard = state.sync_focus_state(&mut effects);
        let after = state.app.a11y_snapshot();
        let batch = EffectBatch::from_snapshots(&before, &after, effects);
        Some((handled, batch, discard))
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
        with_state(|s| is_secure_focus(&s.app.a11y_snapshot())).unwrap_or(true)
    }

    fn is_locked(&self) -> bool {
        with_state(|s| !s.window_open || s.app.is_locked()).unwrap_or(true)
    }

    fn set_cursor(&mut self, cursor: Cursor) {
        let headless = with_state_mut(|s| {
            s.cursor = cursor;
            s.headless
        })
        .unwrap_or(true);
        if !headless {
            view::apply_cursor(cursor);
        }
    }

    fn write_clipboard(&mut self, text: &str) {
        let suppressed = with_state_mut(|s| {
            if s.headless {
                s.headless_effects.clipboard_suppressed += 1;
                true
            } else {
                false
            }
        })
        .unwrap_or(true);
        if !suppressed {
            clipboard::write_text(text);
        }
    }

    fn popup_context_menu(&mut self, items: &[MacMenuItem], at: Point) -> bool {
        if is_headless() {
            with_state_mut(|s| s.headless_effects.menu_suppressed += 1);
            return false;
        }
        let Some((view_ptr, target_ptr)) = active_menu_handles() else {
            return false;
        };
        // SAFETY: `active_menu_handles` returns the live `OFWView` and `OFWMenuTarget` owned by `STATE`.
        unsafe { menu_mac::popup_context_menu(items, at, view_ptr, target_ptr) }
    }

    fn replace_menu_opener(&mut self, opener: Option<NodeId>) -> Option<NodeId> {
        with_state_mut(|s| std::mem::replace(&mut s.menu_opener, opener)).flatten()
    }

    fn menu_opener(&self) -> Option<NodeId> {
        with_state(|s| s.menu_opener).flatten()
    }

    fn deliver_to_opener(&mut self, id: NodeId, ev: Event) {
        let _ = run_app_step(|app| app.deliver_to_opener(id, ev));
    }

    fn take_right_down_point(&mut self) -> Option<Point> {
        with_state_mut(|s| s.right_down.take()).flatten()
    }

    fn dispatch_event(&mut self, ev: Event) {
        let _ = dispatch_event(ev);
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
        let action = with_state_mut(|s| {
            if !s.window_open || s.app.is_locked() {
                return false;
            }
            if s.headless {
                s.headless_effects.announcements_suppressed += 1;
                return false;
            }
            true
        });
        if action == Some(true) {
            crate::a11y::post_announcement(announcement);
        }
    }
}
