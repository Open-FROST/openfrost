//! This module makes the one secure-key tracker call for every keyboard entry point: a `keyDown:`
//! press, a menu key equivalent, which never reaches `keyDown:`, and a `keyUp:`. Admission is
//! decided once, at the press; repeats and releases follow the recorded decision.

use ofw_ui::{Event, Mods};

use crate::app::{self, with_state, with_state_mut};
use crate::app_host::reconcile_secure_input;
use crate::objc::{class, sel, send_id_0, Id};
use crate::secure::{allows_direct_event, filter_direct_batch, KeyDownPlan};
use crate::secure_keys::KeyFollow;
use crate::text_input_ns::{event_is_repeat, event_key_code, is_key_down_event, translate_ns_key};

/// `admit_key_down` makes the tracker call for a `keyDown:` press after reconciling Carbon. A
/// fresh press runs its direct secure batch through the typing filter, the only time the filter
/// judges it, and records the verdict on the press; a repeat follows that record and never reads
/// Carbon. It returns the plan to run, or `None` when the press drops, which wipes its batch.
pub(crate) fn admit_key_down(
    key_code: u16,
    ev: Option<&Event>,
    is_repeat: bool,
    plan: KeyDownPlan,
) -> Option<KeyDownPlan> {
    reconcile_secure_input();
    let (plan, typing_ok) = if is_repeat {
        (Some(plan), true)
    } else {
        filter_press(plan)
    };
    let admitted = track_key(key_code, ev, is_repeat, typing_ok);
    plan.filter(|_| admitted)
}

/// `filter_press` runs a fresh press's direct secure batch through the typing filter and reports
/// the verdict. A refused batch drops here, wiped.
fn filter_press(plan: KeyDownPlan) -> (Option<KeyDownPlan>, bool) {
    match plan {
        KeyDownPlan::Direct(batch) => {
            let secure = with_state(|s| s.window_open.then_some(s.secure_input)).flatten();
            let kept = secure.and_then(|sec| filter_direct_batch(&sec, batch));
            let typing_ok = kept.is_some();
            (kept.map(KeyDownPlan::Direct), typing_ok)
        }
        ime => (Some(ime), true),
    }
}

/// `admit_key_equivalent` makes the same tracker call for a menu key equivalent. A menu command
/// types nothing, so the typing filter judges the key event alone.
fn admit_key_equivalent(key_code: u16, ev: Option<&Event>, is_repeat: bool) -> bool {
    reconcile_secure_input();
    let typing_ok = with_state(|s| ev.is_none_or(|ev| allows_direct_event(&s.secure_input, ev)))
        .unwrap_or(true);
    track_key(key_code, ev, is_repeat, typing_ok)
}

/// `track_key` is the one tracker call: a fresh press records `typing_ok` on the press, and a
/// repeat follows the recorded admission.
fn track_key(key_code: u16, ev: Option<&Event>, is_repeat: bool, typing_ok: bool) -> bool {
    with_state_mut(|s| {
        if !s.window_open {
            return true;
        }
        let snap = s.app.a11y_snapshot();
        let changes = s.app.focus_changes();
        let mods = key_mods(ev);
        let keys = &mut s.pressed_secure_keys;
        if is_repeat {
            keys.follow(key_code, KeyFollow::Repeat, &snap, mods, changes)
        } else {
            keys.admit_press(key_code, &snap, mods, typing_ok, changes)
        }
    })
    .unwrap_or(true)
}

/// `allow_key_up` reports whether a `keyUp:` may dispatch. The release follows the recorded
/// admission of its press and never reads Carbon.
pub(crate) fn allow_key_up(key_code: u16, ev: &Event) -> bool {
    with_state_mut(|s| {
        if !s.window_open {
            return false;
        }
        let snap = s.app.a11y_snapshot();
        let changes = s.app.focus_changes();
        let mods = key_mods(Some(ev));
        let keys = &mut s.pressed_secure_keys;
        keys.follow(key_code, KeyFollow::Release, &snap, mods, changes)
    })
    .unwrap_or(false)
}

/// `key_mods` gives the modifiers of the key event `ev`, or none.
fn key_mods(ev: Option<&Event>) -> Mods {
    match ev {
        Some(Event::Key { mods, .. }) => *mods,
        _ => Mods::NONE,
    }
}

/// `menu_key_equivalent` runs menu bar command `tag` for `event`, the event AppKit is handling. A
/// key equivalent goes through the same tracker call as a `keyDown:` press, so its repeats and
/// release follow it; any other event, such as a mouse click, runs the command as before.
///
/// # Safety
///
/// `event` must be null or a live `NSEvent`, and the call must run on the main thread.
pub(crate) unsafe fn menu_key_equivalent(event: Id, tag: u32) {
    // SAFETY: The caller passes null or a live `NSEvent`.
    if unsafe { is_key_down_event(event) } {
        // SAFETY: `event` is a live key-down `NSEvent`, so it answers the key selectors.
        let (code, is_repeat, key_ev) = unsafe {
            (
                event_key_code(event),
                event_is_repeat(event),
                translate_ns_key(event, true),
            )
        };
        if code.is_some_and(|code| !admit_key_equivalent(code, key_ev.as_ref(), is_repeat)) {
            return;
        }
    }
    app::handle_menu_bar_command(tag);
}

/// `current_event` returns the event AppKit is handling, or null.
pub(crate) fn current_event() -> Id {
    // SAFETY: `NSApplication.sharedApplication` returns the app object, which answers
    // `currentEvent` with nil or the live event it is dispatching.
    unsafe {
        let ns_app = send_id_0(class(c"NSApplication"), sel(c"sharedApplication"));
        send_id_0(ns_app, sel(c"currentEvent"))
    }
}
