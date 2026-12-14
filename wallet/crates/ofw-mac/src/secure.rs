//! This module holds the level-triggered secure-input state machine, Carbon host trait, panic
//! recovery coordinator and key-down routing decision.

use std::panic::{catch_unwind, AssertUnwindSafe};

use ofw_ui::{A11ySnapshot, Event, Key};

use crate::effects::is_secure_focus;
use crate::events::clean_typed_text;
use crate::text_input::EventBatch;
use crate::wipe::WipeOptEvent;

/// This constant matches Carbon's `noErr` status code.
pub const CARBON_NO_ERR: i32 = 0;

/// `CarbonHost` invokes Carbon's counted `EnableSecureEventInput` and `DisableSecureEventInput`.
pub trait CarbonHost {
    /// `enable_secure_input` calls `EnableSecureEventInput` and returns its `OSStatus`.
    fn enable_secure_input(&mut self) -> i32;
    /// `disable_secure_input` calls `DisableSecureEventInput` and returns its `OSStatus`.
    fn disable_secure_input(&mut self) -> i32;
}

/// `SecureInputState` tracks focus, key-window, app-active and close flags to reconcile Carbon
/// secure event input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SecureInputState {
    secure_focus: bool,
    window_key: bool,
    app_active: bool,
    closed: bool,
    enabled: bool,
    reconciling: bool,
}

impl SecureInputState {
    /// `new` starts an open, active application state before the window becomes key.
    pub const fn new() -> SecureInputState {
        SecureInputState::with_app_active(true)
    }

    /// `with_app_active` starts an open state with an explicit initial application activity flag.
    pub const fn with_app_active(app_active: bool) -> SecureInputState {
        SecureInputState {
            secure_focus: false,
            window_key: false,
            app_active,
            closed: false,
            enabled: false,
            reconciling: false,
        }
    }

    /// `is_enabled` reports whether Carbon secure event input was last confirmed on.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// `is_window_key` reports whether the wallet window currently holds key-window status.
    pub const fn is_window_key(&self) -> bool {
        self.window_key
    }

    /// `is_app_active` reports whether the wallet application is currently active.
    pub const fn is_app_active(&self) -> bool {
        self.app_active
    }

    /// `needs_disable` reports whether Carbon secure input stays enabled after wanting off.
    pub const fn needs_disable(&self) -> bool {
        !self.should_enable() && self.enabled
    }

    /// `allows_secure_typing` reports whether direct typing into a secure field is protected.
    pub const fn allows_secure_typing(&self) -> bool {
        !self.secure_focus || self.enabled
    }

    /// `should_enable` computes from current facts whether secure input should be on.
    pub const fn should_enable(&self) -> bool {
        self.secure_focus && self.window_key && self.app_active && !self.closed
    }

    /// `set_secure_focus` updates whether the focused node is a secure text field.
    pub fn set_secure_focus(&mut self, secure: bool) {
        self.secure_focus = secure;
    }

    /// `set_window_key` updates whether the wallet window is the key window.
    pub fn set_window_key(&mut self, key: bool) {
        self.window_key = key;
    }

    /// `set_app_active` updates whether the application is active.
    pub fn set_app_active(&mut self, active: bool) {
        self.app_active = active;
    }

    /// `close_window` marks the window closed so secure input reconciles off.
    pub fn close_window(&mut self) {
        self.closed = true;
    }

    /// `reconcile` updates Carbon secure input on a mismatch and checks `OSStatus`.
    pub fn reconcile(&mut self, carbon: &mut impl CarbonHost) {
        let want = self.should_enable();
        if want && !self.enabled {
            if carbon.enable_secure_input() == CARBON_NO_ERR {
                self.enabled = true;
            }
        } else if !want && self.enabled && carbon.disable_secure_input() == CARBON_NO_ERR {
            self.enabled = false;
        }
    }

    pub(crate) fn begin_reconcile_step(&mut self) -> Option<bool> {
        if self.reconciling {
            return None;
        }
        let want = self.should_enable();
        if want == self.enabled {
            return None;
        }
        self.reconciling = true;
        Some(want)
    }

    pub(crate) fn finish_reconcile_step(&mut self, want: bool, ok: bool) -> bool {
        self.reconciling = false;
        if ok {
            self.enabled = want;
        }
        ok && self.should_enable() != self.enabled
    }
}

/// `reconcile_loop` reconciles shared [`SecureInputState`] without holding a borrow across Carbon.
pub fn reconcile_loop<F>(mut with_state: F, carbon: &mut impl CarbonHost)
where
    F: FnMut(&mut dyn FnMut(&mut SecureInputState)),
{
    loop {
        let mut step = None;
        with_state(&mut |s| step = s.begin_reconcile_step());
        let Some(want) = step else {
            break;
        };
        let status = if want {
            carbon.enable_secure_input()
        } else {
            carbon.disable_secure_input()
        };
        let mut again = false;
        with_state(&mut |s| again = s.finish_reconcile_step(want, status == CARBON_NO_ERR));
        if !again {
            break;
        }
    }
}

/// `RecoveryHost` connects panic recovery to `App`, `ImeState`, input context and Carbon.
pub trait RecoveryHost: CarbonHost {
    /// `republish_and_clear_ime` republishes `App` and clears `ImeState` through
    /// [`crate::text_input::ImeState::clear_after_panic`].
    fn republish_and_clear_ime(&mut self);
    /// `with_secure_state` borrows the host's [`SecureInputState`] briefly.
    fn with_secure_state(&mut self, f: &mut dyn FnMut(&mut SecureInputState));
    /// `discard_input_context` abandons any native input method composition.
    fn discard_input_context(&mut self);
}

fn reconcile_recovery<H: RecoveryHost>(host: &mut H) {
    loop {
        let mut step = None;
        host.with_secure_state(&mut |s| step = s.begin_reconcile_step());
        let Some(want) = step else {
            break;
        };
        let status = if want {
            host.enable_secure_input()
        } else {
            host.disable_secure_input()
        };
        let mut again = false;
        host.with_secure_state(&mut |s| {
            again = s.finish_reconcile_step(want, status == CARBON_NO_ERR);
        });
        if !again {
            break;
        }
    }
}

/// `recover_host` restores snapshot, IME, input context and Carbon state after a caught panic.
pub fn recover_host(host: &mut impl RecoveryHost) {
    host.republish_and_clear_ime();
    reconcile_recovery(host);
    host.discard_input_context();
    reconcile_recovery(host);
}

/// `catch_host_panic` catches unwinding panics, runs `recover_host`, and aborts if recovery panics.
pub fn catch_host_panic<T, H: RecoveryHost>(
    fallback: T,
    host: &mut H,
    body: impl FnOnce(&mut H) -> T,
) -> T {
    match catch_unwind(AssertUnwindSafe(|| body(host))) {
        Ok(value) => value,
        Err(_) => {
            if catch_unwind(AssertUnwindSafe(|| recover_host(host))).is_err() {
                std::process::abort();
            }
            fallback
        }
    }
}

/// `KeyDownPlan` selects between AppKit IME interpretation and direct secure key delivery.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyDownPlan {
    /// This variant sends the event through `interpretKeyEvents:`.
    Ime,
    /// This variant skips `interpretKeyEvents:`, discards composition and dispatches this batch.
    Direct(EventBatch),
}

/// `retry_disable` runs up to `max_attempts` disable calls while [`SecureInputState::needs_disable`]
/// remains true, returning `true` when no pending disable remains.
pub fn retry_disable(
    state: &mut SecureInputState,
    carbon: &mut impl CarbonHost,
    max_attempts: usize,
) -> bool {
    for _ in 0..max_attempts {
        if !state.needs_disable() {
            return true;
        }
        state.reconcile(carbon);
    }
    !state.needs_disable()
}

/// `filter_direct_batch` blocks and wipes a direct secure typing batch when Carbon secure input
/// failed to activate, while still allowing navigation keys such as Tab or Escape.
pub fn filter_direct_batch(secure: &SecureInputState, batch: EventBatch) -> Option<EventBatch> {
    let allowed = batch
        .events
        .iter()
        .all(|ev| allows_direct_event(secure, ev));
    allowed.then_some(batch)
}

/// `allows_direct_event` reports whether `ev` may reach the focused field. While a secure field
/// has focus and Carbon secure input is unconfirmed, text and a character or space key without
/// Command or Control stop. Key admission asks it about a fresh press only; the press's repeats
/// and release follow the recorded verdict.
pub fn allows_direct_event(secure: &SecureInputState, ev: &Event) -> bool {
    let typing = match ev {
        Event::Text(_) | Event::Paste(_) => true,
        Event::Key {
            key: Key::Char(_) | Key::Space,
            mods,
            ..
        } => !mods.cmd && !mods.ctrl,
        _ => false,
    };
    secure.allows_secure_typing() || !typing
}

/// `plan_key_down` decides whether `keyDown:` uses IME or sends direct events for a secure field.
/// `typed` is the text the press types: the caller passes the event's characters only when
/// `press_types_text` judges its key code and modifier flags as typing, so a shortcut or a named
/// key adds no text whether or not it translates.
pub fn plan_key_down(
    snapshot: &A11ySnapshot,
    key_event: Option<Event>,
    typed: Option<&str>,
) -> KeyDownPlan {
    let mut key_event = WipeOptEvent(key_event);
    if !is_secure_focus(snapshot) {
        return KeyDownPlan::Ime;
    }
    let mut events = Vec::new();
    events.extend(key_event.0.take());
    if let Some(text) = typed.and_then(clean_typed_text) {
        events.push(Event::Text(text));
    }
    KeyDownPlan::Direct(EventBatch::secure(snapshot.focus, events))
}
