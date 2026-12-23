//! This module makes the one secure-key tracker call for every keyboard entry point: a `keyDown:`
//! press, a key equivalent of any menu item the app builds, which never reaches `keyDown:`, and a
//! `keyUp:`. Admission is decided once, at the press, from the event's own key code and modifier
//! flags; repeats and releases follow the recorded decision.

use std::cell::Cell;

use ofw_ui::A11ySnapshot;

use crate::app::{catch_app_panic, is_headless, with_state, with_state_mut};
use crate::app_host::reconcile_secure_input;
use crate::app_ime;
use crate::events::press_types_text;
use crate::objc::{class, sel, send_id_0, Id, NIL};
use crate::secure::{filter_direct_batch, KeyDownPlan};
use crate::secure_keys::{KeyFollow, SecureKeyTracker};
use crate::text_input_ns::{is_key_down_event, key_press, KeyPress};

/// `admit_key_down` makes the tracker call for a `keyDown:` press after reconciling Carbon. A
/// fresh press is judged once: by its key code and modifiers, and by the typing filter over its
/// direct secure batch. The verdict is recorded on the press; a repeat follows that record and
/// never reads Carbon. It returns the plan to run, or `None` when the press drops, which wipes
/// its batch.
pub(crate) fn admit_key_down(press: KeyPress, plan: KeyDownPlan) -> Option<KeyDownPlan> {
    let plan = tracked_key_down(press, plan)?;
    let Some(key) = activation(press) else {
        return Some(plan);
    };
    with_state_mut(|s| s.app.allow_key_down(key, press.is_repeat))
        .unwrap_or(false)
        .then_some(plan)
}

fn activation(press: KeyPress) -> Option<ofw_ui::Key> {
    use crate::keycodes::{VK_KEYPAD_ENTER, VK_RETURN, VK_SPACE};
    Some(match press.code {
        VK_SPACE => ofw_ui::Key::Space,
        VK_RETURN | VK_KEYPAD_ENTER => ofw_ui::Key::Enter,
        _ => return None,
    })
}

fn tracked_key_down(press: KeyPress, plan: KeyDownPlan) -> Option<KeyDownPlan> {
    reconcile_secure_input();
    if press.is_repeat {
        let follows = follow_key(press, KeyFollow::Repeat).unwrap_or(true);
        return follows.then_some(plan);
    }
    let (plan, batch_ok) = filter_press(plan);
    let admitted = record_press(press, batch_ok && allows_press(press));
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

/// `allows_press` is the typing filter's verdict on a fresh `press` from its key code and
/// modifiers alone: a press that can type text needs confirmed secure input. It never reads a
/// translated character, so a key that translates to none is judged as well, and it fails closed
/// with no app state.
fn allows_press(press: KeyPress) -> bool {
    let confirmed = with_state(|s| s.secure_input.allows_secure_typing()).unwrap_or(false);
    confirmed || !press_types_text(press.code, press.mods)
}

/// `admit_key_equivalent` makes the same tracker call for a menu key equivalent. A menu command
/// types nothing, so a fresh press is judged by its key code and modifiers alone.
fn admit_key_equivalent(press: KeyPress) -> bool {
    reconcile_secure_input();
    let admitted = if press.is_repeat {
        follow_key(press, KeyFollow::Repeat).unwrap_or(true)
    } else {
        record_press(press, allows_press(press))
    };
    admitted
        && activation(press).is_none_or(|key| {
            with_state_mut(|s| s.app.allow_key_equivalent(key, press.is_repeat)).unwrap_or(true)
        })
}

/// `with_tracker` lends `f` the tracker, the focus snapshot and the focus change count while the
/// window is open.
fn with_tracker<R>(f: impl FnOnce(&mut SecureKeyTracker, &A11ySnapshot, u64) -> R) -> Option<R> {
    with_state_mut(|s| {
        if !s.window_open {
            return None;
        }
        let snap = s.app.a11y_snapshot();
        let changes = s.app.focus_changes();
        Some(f(&mut s.pressed_secure_keys, &snap, changes))
    })
    .flatten()
}

/// `record_press` records `typing_ok` on a fresh press and reports whether it may dispatch.
fn record_press(press: KeyPress, typing_ok: bool) -> bool {
    with_tracker(|keys, snap, changes| {
        keys.admit_press(press.code, snap, press.mods, typing_ok, changes)
    })
    .unwrap_or(true)
}

/// `follow_key` reports whether a repeat or the release of `press` follows its recorded press, or
/// `None` with the window closed.
fn follow_key(press: KeyPress, kind: KeyFollow) -> Option<bool> {
    with_tracker(|keys, snap, changes| keys.follow(press.code, kind, snap, press.mods, changes))
}

/// `allow_key_up` reports whether a `keyUp:` may dispatch. The release follows the recorded
/// admission of its press and never reads Carbon. It runs for every release, also one whose key
/// no longer translates, so the release always ends its tracked press.
pub(crate) fn allow_key_up(press: KeyPress) -> bool {
    follow_key(press, KeyFollow::Release).unwrap_or(false)
}

/// `run_menu_action` runs the chosen menu item's `action` for `event`, the event AppKit is
/// handling. A key equivalent goes through the same tracker call as a `keyDown:` press, so its
/// repeats and release follow it, and a refused press runs nothing; an admitted one runs inside a
/// `keyDown:` bracket. Any other event, such as a mouse click, runs `action` directly.
///
/// # Safety
///
/// `event` must be null or a live `NSEvent`, and the call must run on the main thread.
pub(crate) unsafe fn run_menu_action(event: Id, action: impl FnOnce()) {
    // SAFETY: The caller passes null or a live `NSEvent`.
    if unsafe { is_key_down_event(event) } {
        // SAFETY: `event` is a live key-down `NSEvent`, so it answers the key selectors.
        let press = unsafe { key_press(event) };
        if press.is_some_and(admit_key_equivalent) {
            in_key_down(action);
        }
        return;
    }
    action();
}

/// `in_key_down` runs a keyboard menu `action` inside a `keyDown:` bracket, as a nested
/// `keyDown:` runs, so the command stops every event batch in flight and aborts a press it
/// interrupts. With the window closed, `action` runs alone.
fn in_key_down(action: impl FnOnce()) {
    let mut action = Some(action);
    // The command runs inside its own catcher, so a caught panic still ends the bracket and hands
    // an interrupted `keyDown:` its origin back.
    app_ime::key_down(|| {
        if let Some(run) = action.take() {
            catch_app_panic((), run);
        }
    });
    if let Some(run) = action {
        run();
    }
}

thread_local! {
    /// `HEADLESS_EVENT` stands in for `NSApp.currentEvent` while a headless host chooses a menu
    /// item, since no AppKit event loop runs there.
    static HEADLESS_EVENT: Cell<Id> = const { Cell::new(NIL) };
}

/// `with_headless_event` runs `f` while `current_event` returns `event` on a headless host. The
/// previous event comes back when `f` returns or unwinds.
///
/// # Safety
///
/// `event` must be null or a live `NSEvent` until `f` returns.
pub(crate) unsafe fn with_headless_event(event: Id, f: impl FnOnce()) {
    struct Restore(Id);
    impl Drop for Restore {
        fn drop(&mut self) {
            HEADLESS_EVENT.set(self.0);
        }
    }
    let _restore = Restore(HEADLESS_EVENT.replace(event));
    f();
}

/// `current_event` returns the event AppKit is handling, or null. A headless host returns the
/// event `with_headless_event` set.
pub(crate) fn current_event() -> Id {
    if is_headless() {
        return HEADLESS_EVENT.get();
    }
    // SAFETY: `NSApplication.sharedApplication` returns the app object, which answers
    // `currentEvent` with nil or the live event it is dispatching.
    unsafe {
        let ns_app = send_id_0(class(c"NSApplication"), sel(c"sharedApplication"));
        send_id_0(ns_app, sel(c"currentEvent"))
    }
}
