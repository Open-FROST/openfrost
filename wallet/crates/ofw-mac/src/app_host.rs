//! This module drives host steps, panic recovery, Carbon retries and targeted event delivery.

use std::mem::transmute;

use ofw_ui::{A11yAction, A11yResult, A11yValue, App, AppEffect, Cursor, Event, Handled, NodeId};

use crate::app::{active_handles, is_headless, try_with_state, try_with_state_mut, with_state_mut};
use crate::app_effects::apply_effect_batch;
use crate::effects::{is_secure_focus, EffectBatch};
use crate::objc::{objc_msgSend, sel, Id, OwnedObj, Sel, NIL};
use crate::secure::{catch_host_panic, reconcile_loop, CarbonHost, RecoveryHost, SecureInputState};
use crate::secure_mac::MacCarbonHost;
use crate::wipe::WipeEventGuard;
use crate::{app_ime, view};

const MAX_DISABLE_RETRIES: u8 = 8;
const DISABLE_RETRY_DELAY_SECS: f64 = 0.05;

pub(crate) struct HostStep {
    pub(crate) handled: Handled,
    pub(crate) batch: EffectBatch,
    pub(crate) discard: Option<Id>,
    pub(crate) saw_lock: bool,
}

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
            s.cursor = Cursor::Default;
            s.right_down = None;
            s.menu_opener = None;
            s.pressed_secure_keys.clear();
            if let Some(owner) = s.ime.clear_after_panic() {
                let _ = s.app.cancel_composition(owner);
            }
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
            if !is_headless() {
                // SAFETY: `active_handles` returns the live `OFWView` owned by `STATE`.
                unsafe { view::request_redraw(view_ptr) };
            }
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
            let _ = try_with_state_mut(|s| {
                s.secure_input
                    .set_secure_focus(is_secure_focus(&s.app.a11y_snapshot()));
                f(&mut s.secure_input);
            });
        },
        &mut MacCarbonHost,
    );
    schedule_disable_retry_if_needed();
}

pub(crate) fn retry_disable_secure_input_callback() {
    reconcile_secure_input();
}

fn schedule_disable_retry_if_needed() {
    let delegate = try_with_state_mut(|s| {
        if s.headless || !s.secure_input.needs_disable() {
            s.disable_retries = 0;
            return None;
        }
        if s.disable_retries >= MAX_DISABLE_RETRIES {
            return None;
        }
        s.disable_retries += 1;
        let ptr = s.app_delegate_ptr();
        (!ptr.is_null()).then_some(ptr)
    })
    .flatten();
    if let Some(raw) = delegate {
        // SAFETY: `raw` is the live `OFWAppDelegate` owned by `STATE` on the main thread.
        let keep = unsafe { OwnedObj::retain(raw) };
        // SAFETY: `NSObject` responds to `performSelector:withObject:afterDelay:` on main thread.
        unsafe {
            let f: extern "C" fn(Id, Sel, Sel, Id, f64) = transmute(objc_msgSend as *const ());
            f(
                keep.as_ptr(),
                sel(c"performSelector:withObject:afterDelay:"),
                sel(c"ofwRetryDisableSecureInput:"),
                NIL,
                DISABLE_RETRY_DELAY_SECS,
            );
        }
    }
}

pub(crate) fn finish_host_step(step: Option<HostStep>) -> Handled {
    let Some(HostStep {
        handled,
        batch,
        discard,
        saw_lock,
    }) = step
    else {
        return Handled::No;
    };
    reconcile_secure_input();
    sync_a11y_for_lock(saw_lock);
    if let Some(view_ptr) = discard {
        app_ime::discard_native_input_context(view_ptr);
        reconcile_secure_input();
    }
    apply_effect_batch(batch);
    reconcile_secure_input();
    sync_a11y_for_lock(false);
    handled
}

/// `sync_a11y_for_lock` tears the bridge down whenever a step was locked at any point, even if it
/// ends unlocked. The lock teardown keeps the bridge's locked flag, so the following sync rebuilds
/// every element and posts the layout and focus notifications VoiceOver needs after unlock.
fn sync_a11y_for_lock(saw_lock: bool) {
    let state = try_with_state(|s| (s.window_open, s.app.is_locked()));
    match state {
        Some((true, true)) => crate::a11y::sync_live_state(),
        Some((true, false)) if saw_lock => {
            crate::a11y::lock_teardown_live_state();
            crate::a11y::sync_live_state();
        }
        _ => {}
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
        let (result, effects) = state.app.perform_a11y(id, action, value);
        Some((result, state.finish_step(&before, Handled::No, effects)))
    })
    .flatten();
    let Some((result, step)) = outcome else {
        return A11yResult::Unsupported;
    };
    let _ = finish_host_step(Some(step));
    crate::a11y::sync_live_state();
    result
}

/// `deliver_to_node` sends `ev` directly to `id` through `App::deliver_to_mut` and wipes buffers.
pub fn deliver_to_node(id: NodeId, mut ev: Event) -> Handled {
    let guard = WipeEventGuard(&mut ev);
    deliver_to_node_mut(id, guard.0)
}

pub(crate) fn deliver_to_node_mut(id: NodeId, ev: &mut Event) -> Handled {
    let guard = WipeEventGuard(ev);
    run_app_step(|app| app.deliver_to_mut(id, guard.0))
}

pub(crate) fn deliver_to_opener_mut(id: NodeId, ev: &mut Event) -> Handled {
    let guard = WipeEventGuard(ev);
    run_app_step(|app| app.deliver_to_opener_mut(id, guard.0))
}

/// `cancel_composition_of` sends the cancel of a discarded composition to `owner` through
/// `App::cancel_composition` and applies its effects. The cancel passes a modal and the lock.
pub(crate) fn cancel_composition_of(owner: NodeId) {
    let _ = run_app_step(|app| (Handled::No, app.cancel_composition(owner)));
}

fn run_app_step(step: impl FnOnce(&mut App) -> (Handled, Vec<AppEffect>)) -> Handled {
    let step = with_state_mut(|state| {
        if !state.window_open {
            return None;
        }
        let before = state.app.a11y_snapshot();
        let (handled, effects) = step(&mut state.app);
        Some(state.finish_step(&before, handled, effects))
    })
    .flatten();
    finish_host_step(step)
}
